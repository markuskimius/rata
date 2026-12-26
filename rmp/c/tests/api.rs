//! The C interface called from Rust: what `info` reports as the program,
//! and stopping a server without freeing it.

use rata::rmp::client::{Client, ClientOptions};
use rata_rmp::*;
use std::ffi::CStr;
use std::ptr::{null, null_mut};

/// A server with no topics of its own on a free port, started.
unsafe fn serve(program: Option<&CStr>) -> *mut rmp_server {
    unsafe {
        let o = rmp_server_options_new(c"TEST".as_ptr());
        assert_eq!(
            rmp_server_options_listen(o, c"127.0.0.1:0".as_ptr(), null_mut()),
            0
        );
        if let Some(p) = program {
            assert_eq!(rmp_server_options_program(o, p.as_ptr(), null_mut()), 0);
        }
        let s = rmp_server_new(o);
        assert_eq!(rmp_server_start(s, null_mut()), 0);
        s
    }
}

fn info_server(port: u16) -> String {
    let mut c = Client::connect(ClientOptions::new("127.0.0.1", port)).unwrap();
    let r = c.request("info", None::<&()>).unwrap();
    let v: serde_json::Value = r.content().unwrap();
    v["server"].as_str().unwrap().to_string()
}

#[test]
fn info_reports_the_program() {
    unsafe {
        let s = serve(None);
        let want = format!("rata-rmp {} (c)", env!("CARGO_PKG_VERSION"));
        assert_eq!(info_server(rmp_server_port(s, 0)), want);
        rmp_server_free(s);

        let s = serve(Some(c"prices-example 1.0"));
        assert_eq!(info_server(rmp_server_port(s, 0)), "prices-example 1.0");
        rmp_server_free(s);

        let o = rmp_server_options_new(c"TEST".as_ptr());
        let mut err: rmp_error = std::mem::zeroed();
        assert_eq!(rmp_server_options_program(o, null(), &mut err), -1);
        assert_eq!(
            CStr::from_ptr(err.code.as_ptr()).to_str().unwrap(),
            "invalid_argument"
        );
        rmp_server_options_free(o);
    }
}

#[test]
fn stop_without_freeing() {
    unsafe {
        let s = serve(None);
        let port = rmp_server_port(s, 0);
        let mut c = Client::connect(ClientOptions::new("127.0.0.1", port)).unwrap();
        assert_eq!(rmp_server_stop(s, null_mut()), 0);
        assert_eq!(rmp_server_port(s, 0), 0);
        let e = c.request("ping", None::<&()>).unwrap_err();
        // Usually the abort; on Windows a reset can arrive first and lose it.
        let codes = ["shutdown", "closed", "connect_failed"];
        assert!(codes.contains(&e.code.as_str()), "{}", e.code);
        assert_eq!(rmp_server_stop(s, null_mut()), 0); // again: nothing to do
        let mut err: rmp_error = std::mem::zeroed();
        assert_eq!(rmp_server_start(s, &mut err), -1); // can't start again
        assert_eq!(rmp_server_stop(null_mut(), null_mut()), -1);
        rmp_server_free(s);
    }
}
