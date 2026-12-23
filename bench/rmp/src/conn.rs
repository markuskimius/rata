//! A connection: plain TCP or TLS (rustls), in one of two waiting modes.
//! `Sleep` uses blocking sockets, so the thread sleeps in the kernel until
//! data arrives. `Busy` uses non-blocking sockets and spins.

use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer, ServerName};
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::sync::Arc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Sleep,
    Busy,
}

pub enum Conn {
    Plain {
        sock: TcpStream,
        mode: Mode,
    },
    Tls {
        sock: TcpStream,
        tls: Box<rustls::Connection>,
        mode: Mode,
    },
}

fn spin<T>(mode: Mode, mut f: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    loop {
        match f() {
            Err(e) if e.kind() == io::ErrorKind::WouldBlock && mode == Mode::Busy => {
                std::hint::spin_loop()
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            r => return r,
        }
    }
}

impl Conn {
    /// Wrap a connected socket; for TLS, finish the handshake first.
    pub fn new(sock: TcpStream, tls: Option<rustls::Connection>, mode: Mode) -> io::Result<Conn> {
        sock.set_nodelay(true)?;
        let conn = match tls {
            None => Conn::Plain { sock, mode },
            Some(mut tls) => {
                let mut s = sock;
                while tls.is_handshaking() {
                    tls.complete_io(&mut s)?;
                }
                Conn::Tls {
                    sock: s,
                    tls: Box::new(tls),
                    mode,
                }
            }
        };
        Ok(conn)
    }

    /// Switch to the measuring mode (handshakes run blocking).
    pub fn start(&self) -> io::Result<()> {
        match self {
            Conn::Plain { sock, mode } | Conn::Tls { sock, mode, .. } => {
                sock.set_nonblocking(*mode == Mode::Busy)
            }
        }
    }

    /// Read some bytes; 0 means the peer closed.
    pub fn recv(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        match self {
            Conn::Plain { sock, mode } => spin(*mode, || sock.read(buf)),
            Conn::Tls { sock, tls, mode } => loop {
                match tls.reader().read(buf) {
                    Ok(n) => return Ok(n),
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                    Err(e) => return Err(e),
                }
                let n = spin(*mode, || tls.read_tls(sock))?;
                if n == 0 {
                    return Ok(0);
                }
                tls.process_new_packets().map_err(io::Error::other)?;
            },
        }
    }

    /// Write everything.
    pub fn send(&mut self, data: &[u8]) -> io::Result<()> {
        match self {
            Conn::Plain { sock, mode } => {
                let mut off = 0;
                while off < data.len() {
                    off += spin(*mode, || sock.write(&data[off..]))?;
                }
                Ok(())
            }
            Conn::Tls { sock, tls, mode } => {
                // rustls buffers at most 64 KiB of plaintext: feed it in
                // pieces, writing records out whenever it is full.
                let mut off = 0;
                while off < data.len() {
                    let n = tls.writer().write(&data[off..])?;
                    off += n;
                    if n == 0 || off == data.len() {
                        while tls.wants_write() {
                            spin(*mode, || tls.write_tls(sock))?;
                        }
                    }
                }
                Ok(())
            }
        }
    }
}

// rustls marks the ring provider deprecated (no post-quantum key exchange);
// it is kept here to compare the two backends.
#[allow(deprecated)]
fn provider() -> rustls::crypto::CryptoProvider {
    #[cfg(feature = "aws")]
    return rustls::crypto::aws_lc_rs::default_provider();
    #[cfg(all(feature = "ring", not(feature = "aws")))]
    return rustls::crypto::ring::default_provider();
}

pub fn provider_name() -> &'static str {
    if cfg!(feature = "aws") {
        "aws-lc-rs"
    } else {
        "ring"
    }
}

/// A self-signed certificate for "localhost", and configs that use it.
pub struct TlsSetup {
    pub server: Arc<rustls::ServerConfig>,
    pub client: Arc<rustls::ClientConfig>,
}

impl TlsSetup {
    pub fn new() -> TlsSetup {
        let ck = rcgen::generate_simple_self_signed(vec!["localhost".into(), "127.0.0.1".into()])
            .unwrap();
        let cert = CertificateDer::from(ck.cert.der().to_vec());
        let key = PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(ck.signing_key.serialize_der()));
        let p = Arc::new(provider());
        let server = rustls::ServerConfig::builder_with_provider(p.clone())
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(vec![cert.clone()], key)
            .unwrap();
        let mut roots = rustls::RootCertStore::empty();
        roots.add(cert).unwrap();
        let client = rustls::ClientConfig::builder_with_provider(p)
            .with_protocol_versions(&[&rustls::version::TLS13])
            .unwrap()
            .with_root_certificates(roots)
            .with_no_client_auth();
        TlsSetup {
            server: Arc::new(server),
            client: Arc::new(client),
        }
    }

    pub fn server_conn(&self) -> rustls::Connection {
        rustls::ServerConnection::new(self.server.clone())
            .unwrap()
            .into()
    }

    pub fn client_conn(&self) -> rustls::Connection {
        let name = ServerName::try_from("localhost").unwrap();
        rustls::ClientConnection::new(self.client.clone(), name)
            .unwrap()
            .into()
    }
}
