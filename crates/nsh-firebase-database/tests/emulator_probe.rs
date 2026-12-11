use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

fn http(method: &str, path: &str, body: &str) -> String {
    let mut s = TcpStream::connect("127.0.0.1:19000").unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    write!(
        s,
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:19000\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut out = Vec::new();
    let _ = s.read_to_end(&mut out);
    String::from_utf8_lossy(&out).into_owned()
}

fn frame(s: &mut TcpStream, text: &str) {
    let mut f = vec![0x81u8];
    if text.len() < 126 {
        f.push(0x80 | text.len() as u8);
    } else {
        f.push(0x80 | 126);
        f.extend((text.len() as u16).to_be_bytes());
    }
    f.extend([0, 0, 0, 0]);
    f.extend(text.as_bytes());
    s.write_all(&f).unwrap();
}

fn drain(s: &mut TcpStream) -> String {
    s.set_read_timeout(Some(Duration::from_millis(700)))
        .unwrap();
    let mut all = Vec::new();
    let mut buf = [0u8; 4096];
    while let Ok(n) = s.read(&mut buf) {
        if n == 0 {
            all.extend(b"<EOF>");
            break;
        }
        all.extend(&buf[..n]);
    }
    String::from_utf8_lossy(&all).into_owned()
}

#[ignore = "sandbox: needs emulator suite"]
#[test]
fn probe() {
    println!(
        "PROBE put {}",
        http("PUT", "/probe.json", "{\"a\":1,\"b\":{\"x\":true}}")
    );
    for ns in [
        "",
        "&ns=demo-nsh",
        "&ns=demo-nsh-default-rtdb",
        "&ns=fake-server",
    ] {
        println!(
            "PROBE rest {ns} {}",
            http("GET", &format!("/probe.json?q=1{ns}"), "")
        );
        let mut s = TcpStream::connect("127.0.0.1:19000").unwrap();
        write!(s, "GET /.ws?v=5{ns} HTTP/1.1\r\nHost: 127.0.0.1:19000\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n").unwrap();
        println!("PROBE open [{ns}] {}", drain(&mut s));
        for m in [
            r#"{"t":"d","d":{"r":1,"a":"q","b":{"p":"/probe","h":""}}}"#,
            r#"{"t":"d","d":{"r":2,"a":"q","b":{"p":"/probe-empty","h":""}}}"#,
            r#"{"t":"c","d":{"t":"p","d":{}}}"#,
            "0",
            r#"{"t":"d","d":{"r":3,"a":"g","b":{"p":"/probe","q":{"l":1,"vf":"l","i":".key"}}}}"#,
            r#"{"t":"d","d":{"r":4,"a":"q","b":{"p":"/probe","q":{"l":1,"vf":"r"},"t":1,"h":""}}}"#,
            r#"{"t":"d","d":{"r":5,"a":"p","b":{"p":"/probe/c","d":5,"h":"wrong"}}}"#,
            r#"{"t":"d","d":{"r":6,"a":"p","b":{"p":"/probe/c","d":{".sv":"timestamp"}}}}"#,
            r#"{"t":"d","d":{"r":7,"a":"m","b":{"p":"/probe","d":{"b/x":null,"d/e":1}}}}"#,
            r#"{"t":"d","d":{"r":8,"a":"auth","b":{"cred":"eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.eyJpc3MiOiJodHRwczovL3NlY3VyZXRva2VuLmdvb2dsZS5jb20vZGVtby1uc2giLCJhdWQiOiJkZW1vLW5zaCIsImlhdCI6MTcwMDAwMDAwMCwiZXhwIjo0MTAwMDAwMDAwLCJzdWIiOiJwcm9iZSIsInVzZXJfaWQiOiJwcm9iZSJ9."}}}"#,
            r#"{"t":"d","d":{"r":9,"a":"auth","b":{"cred":"eyJhbGciOiJub25lIiwidHlwIjoiSldUIn0.eyJpc3MiOiJodHRwczovL3NlY3VyZXRva2VuLmdvb2dsZS5jb20vZGVtby1uc2giLCJhdWQiOiJkZW1vLW5zaCIsImlhdCI6MTcwMDAwMDAwMCwiZXhwIjoxNzAwMDAwMDAxLCJzdWIiOiJwcm9iZSIsInVzZXJfaWQiOiJwcm9iZSJ9."}}}"#,
            r#"{"t":"d","d":{"r":10,"a":"unauth","b":{}}}"#,
            r#"{"t":"d","d":{"r":11,"a":"appcheck","b":{"token":"x"}}}"#,
            r#"{"t":"d","d":{"r":12,"a":"n","b":{"p":"/probe"}}}"#,
            r#"{"t":"d","d":{"r":13,"a":"o","b":{"p":"/probe/gone","d":true}}}"#,
        ] {
            frame(&mut s, m);
            println!("PROBE > {m}\nPROBE < {}", drain(&mut s));
        }
    }
    panic!("probe done");
}
