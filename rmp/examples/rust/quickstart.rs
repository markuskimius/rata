//! The quick start in docs/develop/languages/rust.md: a service with one topic, and a
//! client asking it, in one program.
//!
//!     cargo run --example rmp-quickstart [PORT]

use std::error::Error;
use std::net::SocketAddr;

fn main() -> Result<(), Box<dyn Error>> {
    let port: u16 = match std::env::args().nth(1) {
        Some(p) => p.parse()?,
        None => 7771,
    };

    // [doc: server]
    use rata::rmp::server::{self, Reply, ServerOptions, Topics};

    let mut topics = Topics::new();
    topics.add("hello", |req| match req.content::<String>() {
        Ok(name) => Reply::json(&format!("hello, {name}")),
        Err(invalid) => invalid, // the content isn't a string: invalid_content
    })?;
    let opts = ServerOptions {
        service: "HELLO".into(),
        listen: vec![SocketAddr::from(([127, 0, 0, 1], port))],
        ..ServerOptions::default()
    };
    let server = server::start(opts, topics)?; // serves on its own thread until server.stop()
    // [/doc]

    // [doc: client]
    use rata::rmp::client::{Client, ClientOptions};

    let mut client = Client::connect(ClientOptions::new("127.0.0.1", port))?;
    let reply = client.request("hello", Some("world"))?;
    println!("{} {}", reply.status.as_str(), reply.content::<String>()?); // ok hello, world
    client.close();
    // [/doc]

    server.stop();
    Ok(())
}
