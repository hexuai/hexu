//! Downloads against a server whose certificate comes from a private authority, as a company proxy
//! that inspects TLS presents one, and through a SOCKS proxy.
#![allow(deprecated, reason = "the ring provider, as hexu itself installs")]

use hexu_installer::net::Net;
use rcgen::{BasicConstraints, CertificateParams, CertifiedIssuer, IsCa, KeyPair};
use rustls::{ServerConfig, ServerConnection, StreamOwned, pki_types::PrivateKeyDer};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::{Arc, mpsc},
    thread,
};

/// Answers one request.
fn answer(stream: &mut (impl Read + Write)) {
    let mut input = BufReader::new(&mut *stream);
    loop {
        let mut line = String::new();
        // A client that rejects the certificate leaves before it sends anything.
        if input.read_line(&mut line).unwrap_or(0) == 0 {
            return;
        }
        if line == "\r\n" {
            break;
        }
    }
    stream
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok")
        .unwrap();
    stream.flush().unwrap();
}

/// A private authority and an address on `localhost` that presents a certificate it signed.
fn private_server() -> (String, String) {
    let mut ca = CertificateParams::new(Vec::new()).unwrap();
    ca.is_ca = IsCa::Ca(BasicConstraints::Unconstrained);
    let ca = CertifiedIssuer::self_signed(ca, KeyPair::generate().unwrap()).unwrap();
    let key = KeyPair::generate().unwrap();
    let leaf = CertificateParams::new(vec!["localhost".into()])
        .unwrap()
        .signed_by(&key, &ca)
        .unwrap();
    let config = Arc::new(
        ServerConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
            .with_safe_default_protocol_versions()
            .unwrap()
            .with_no_client_auth()
            .with_single_cert(
                vec![leaf.der().clone()],
                PrivateKeyDer::Pkcs8(key.serialize_der().into()),
            )
            .unwrap(),
    );
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "https://localhost:{}/file",
        listener.local_addr().unwrap().port()
    );
    thread::spawn(move || {
        for stream in listener.incoming() {
            let connection = ServerConnection::new(config.clone()).unwrap();
            answer(&mut StreamOwned::new(connection, stream.unwrap()));
        }
    });
    (ca.pem(), url)
}

/// A SOCKS5 proxy that reports the names it is asked to resolve.
fn socks_proxy() -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let proxy = format!("socks5h://{}", listener.local_addr().unwrap());
    let (sender, asked) = mpsc::channel();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut head = [0; 2];
            stream.read_exact(&mut head).unwrap();
            stream.read_exact(&mut vec![0; head[1].into()]).unwrap();
            stream.write_all(&[5, 0]).unwrap();
            let mut request = [0; 5];
            stream.read_exact(&mut request).unwrap();
            // Address type 3 is a name for the proxy to resolve.
            assert_eq!(request[..4], [5, 1, 0, 3]);
            let mut name = vec![0; request[4].into()];
            stream.read_exact(&mut name).unwrap();
            stream.read_exact(&mut [0; 2]).unwrap();
            sender.send(String::from_utf8(name).unwrap()).unwrap();
            stream.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).unwrap();
            answer(&mut stream);
        }
    });
    (proxy, asked)
}

// One test, because the environment and the loaded certificates belong to the whole process.
#[test]
fn downloads_trust_the_system_certificates_and_use_a_socks_proxy() {
    rustls::crypto::ring::default_provider()
        .install_default()
        .unwrap();
    let (ca, trusted) = private_server();
    let (_, unknown) = private_server();
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("ca.pem");
    std::fs::write(&file, ca).unwrap();
    // SAFETY: nothing else in this process reads the environment yet.
    unsafe {
        for name in [
            "http_proxy",
            "https_proxy",
            "HTTPS_PROXY",
            "all_proxy",
            "ALL_PROXY",
            "no_proxy",
            "NO_PROXY",
        ] {
            std::env::remove_var(name);
        }
        std::env::set_var("SSL_CERT_FILE", &file);
    }

    let mut response = Net::default().get(&trusted, true, false).unwrap();
    assert_eq!(response.body_mut().read_to_string().unwrap(), "ok");
    let error = Net::default().get(&unknown, true, false).unwrap_err();
    assert!(error.to_string().contains("is not trusted"), "{error}");

    let (proxy, asked) = socks_proxy();
    // SAFETY: the server threads do not touch the environment.
    unsafe { std::env::set_var("ALL_PROXY", &proxy) };
    let mut response = Net::default()
        .get("http://hexu.invalid/file", true, false)
        .unwrap();
    assert_eq!(response.body_mut().read_to_string().unwrap(), "ok");
    assert_eq!(asked.try_recv().unwrap(), "hexu.invalid");

    // SAFETY: as above.
    unsafe { std::env::set_var("ALL_PROXY", "ftp://me:secret@proxy") };
    let error = Net::default()
        .get("http://hexu.invalid/file", true, false)
        .unwrap_err()
        .to_string();
    // Windows ignores the case of names, so the first spelling that is asked for matches there.
    let name = if cfg!(windows) {
        "all_proxy"
    } else {
        "ALL_PROXY"
    };
    assert!(
        error.contains(&format!("{name} is not a proxy address")),
        "{error}"
    );
    assert!(!error.contains("secret"), "{error}");
}
