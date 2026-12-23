package io.github.markuskimius.rata.rmp;

import java.io.ByteArrayInputStream;
import java.io.IOException;
import java.nio.charset.StandardCharsets;
import java.nio.file.Files;
import java.nio.file.Path;
import java.security.GeneralSecurityException;
import java.security.KeyFactory;
import java.security.KeyStore;
import java.security.PrivateKey;
import java.security.cert.Certificate;
import java.security.cert.CertificateException;
import java.security.cert.CertificateFactory;
import java.security.cert.X509Certificate;
import java.security.spec.PKCS8EncodedKeySpec;
import java.util.ArrayList;
import java.util.Base64;
import java.util.Collection;
import java.util.List;
import javax.net.ssl.KeyManagerFactory;
import javax.net.ssl.SSLContext;
import javax.net.ssl.TrustManager;
import javax.net.ssl.TrustManagerFactory;
import javax.net.ssl.X509TrustManager;

/** TLS contexts from PEM files (the files rata writes). */
public final class Tls {
    private Tls() {}

    /** The certificates in a PEM file. */
    public static List<X509Certificate> readCertificates(Path pem) throws IOException {
        try {
            CertificateFactory cf = CertificateFactory.getInstance("X.509");
            Collection<? extends Certificate> all = cf.generateCertificates(new ByteArrayInputStream(Files.readAllBytes(pem)));
            List<X509Certificate> out = new ArrayList<>();
            for (Certificate c : all) out.add((X509Certificate) c);
            if (out.isEmpty()) throw new IOException(pem + ": no certificate in the file");
            return out;
        } catch (CertificateException e) {
            throw new IOException(pem + ": " + e.getMessage(), e);
        }
    }

    /** A PKCS#8 private key ("BEGIN PRIVATE KEY"): EC, RSA, or Ed25519. */
    public static PrivateKey readPrivateKey(Path pem) throws IOException {
        String text = new String(Files.readAllBytes(pem), StandardCharsets.US_ASCII);
        int b = text.indexOf("-----BEGIN PRIVATE KEY-----");
        int e = text.indexOf("-----END PRIVATE KEY-----");
        if (b < 0 || e < b) throw new IOException(pem + ": no PKCS#8 private key (BEGIN PRIVATE KEY) in the file");
        byte[] der = Base64.getMimeDecoder().decode(text.substring(b + 27, e));
        for (String alg : new String[] {"EC", "RSA", "Ed25519"}) {
            try {
                return KeyFactory.getInstance(alg).generatePrivate(new PKCS8EncodedKeySpec(der));
            } catch (GeneralSecurityException ignored) {
                // Try the next algorithm.
            }
        }
        throw new IOException(pem + ": unsupported private key");
    }

    /** A server context from a PEM certificate chain and private key. */
    public static SSLContext server(Path certFile, Path keyFile) throws IOException {
        try {
            List<X509Certificate> chain = readCertificates(certFile);
            KeyStore ks = KeyStore.getInstance("PKCS12");
            ks.load(null, null);
            ks.setKeyEntry("host", readPrivateKey(keyFile), new char[0], chain.toArray(new Certificate[0]));
            KeyManagerFactory kmf = KeyManagerFactory.getInstance(KeyManagerFactory.getDefaultAlgorithm());
            kmf.init(ks, new char[0]);
            SSLContext ctx = SSLContext.getInstance("TLS");
            ctx.init(kmf.getKeyManagers(), null, null);
            return ctx;
        } catch (GeneralSecurityException e) {
            throw new IOException("TLS setup failed: " + e.getMessage(), e);
        }
    }

    /** A client context trusting only the authorities in {@code caFile}. */
    public static SSLContext clientTrusting(Path caFile) throws IOException {
        return client(trustManager(readCertificates(caFile)));
    }

    /** A client context trusting the JDK's authorities, plus ca.crt in
     * {@code ownCaDir} if there is one. */
    public static SSLContext clientDefault(Path ownCaDir) throws IOException {
        try {
            TrustManagerFactory tmf = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm());
            tmf.init((KeyStore) null);
            X509TrustManager system = firstX509(tmf.getTrustManagers());
            Path own = ownCaDir == null ? null : ownCaDir.resolve("ca.crt");
            if (own == null || !Files.isRegularFile(own)) return client(system);
            X509TrustManager mine = trustManager(readCertificates(own));
            return client(new X509TrustManager() {
                @Override
                public void checkClientTrusted(X509Certificate[] chain, String authType) throws CertificateException {
                    system.checkClientTrusted(chain, authType);
                }

                @Override
                public void checkServerTrusted(X509Certificate[] chain, String authType) throws CertificateException {
                    try {
                        mine.checkServerTrusted(chain, authType);
                    } catch (CertificateException e) {
                        system.checkServerTrusted(chain, authType);
                    }
                }

                @Override
                public X509Certificate[] getAcceptedIssuers() {
                    List<X509Certificate> all = new ArrayList<>(List.of(system.getAcceptedIssuers()));
                    all.addAll(List.of(mine.getAcceptedIssuers()));
                    return all.toArray(new X509Certificate[0]);
                }
            });
        } catch (GeneralSecurityException e) {
            throw new IOException("TLS setup failed: " + e.getMessage(), e);
        }
    }

    private static X509TrustManager trustManager(List<X509Certificate> cas) throws IOException {
        try {
            KeyStore ks = KeyStore.getInstance("PKCS12");
            ks.load(null, null);
            int i = 0;
            for (X509Certificate c : cas) ks.setCertificateEntry("ca" + i++, c);
            TrustManagerFactory tmf = TrustManagerFactory.getInstance(TrustManagerFactory.getDefaultAlgorithm());
            tmf.init(ks);
            return firstX509(tmf.getTrustManagers());
        } catch (GeneralSecurityException e) {
            throw new IOException("TLS setup failed: " + e.getMessage(), e);
        }
    }

    private static X509TrustManager firstX509(TrustManager[] tms) {
        for (TrustManager t : tms) if (t instanceof X509TrustManager) return (X509TrustManager) t;
        throw new IllegalStateException("no X.509 trust manager");
    }

    private static SSLContext client(X509TrustManager tm) throws IOException {
        try {
            SSLContext ctx = SSLContext.getInstance("TLS");
            ctx.init(null, new TrustManager[] {tm}, null);
            return ctx;
        } catch (GeneralSecurityException e) {
            throw new IOException("TLS setup failed: " + e.getMessage(), e);
        }
    }
}
