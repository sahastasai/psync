//! `psync::snapshot` against a real etcd (its JSON gateway): an increment whose key another client
//! writes between the read and the moment. Unguarded, the other write is lost; guarded, the
//! commit is refused and the replay in program order gives the right value.
//!
//! Needs `etcd` on PATH (pinned: `nix-shell -p etcd_3_5`, 3.5.33). Skipped without it, unless
//! `PSYNC_ETCD=required`.
use psync::snapshot::{Snapshot, Versioned};
use serde_json::{Value, json};
use std::{
    future::Future,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    pin::pin,
    process::{Child, Command, Stdio},
    task::{Context, Poll, Waker},
    time::{Duration, Instant},
};

fn block_on<T>(f: impl Future<Output = T>) -> T {
    let mut f = pin!(f);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
}

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

fn b64(bytes: &[u8]) -> String {
    let mut out = String::new();
    for c in bytes.chunks(3) {
        let n = c
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, &b)| n | (b as u32) << (16 - 8 * i));
        for i in 0..4 {
            out.push(if i <= c.len() {
                B64[(n >> (18 - 6 * i) & 63) as usize] as char
            } else {
                '='
            });
        }
    }
    out
}

fn unb64(s: &str) -> Vec<u8> {
    let six: Vec<u32> = s
        .bytes()
        .filter(|&b| b != b'=')
        .map(|b| B64.iter().position(|&x| x == b).unwrap() as u32)
        .collect();
    six.chunks(4)
        .flat_map(|c| {
            let n = c
                .iter()
                .enumerate()
                .fold(0, |n, (i, &v)| n | v << (18 - 6 * i));
            (0..c.len() - 1).map(move |i| (n >> (16 - 8 * i)) as u8)
        })
        .collect()
}

/// A throwaway etcd on free ports, killed on drop.
struct Etcd(Child, u16);

impl Etcd {
    fn start() -> Option<Self> {
        let port = || {
            TcpListener::bind("127.0.0.1:0")
                .unwrap()
                .local_addr()
                .unwrap()
                .port()
        };
        let (client, peer) = (port(), port());
        let dir = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("etcd-{client}"));
        let child = Command::new("etcd")
            .args(["--data-dir", dir.to_str()?, "--listen-client-urls"])
            .arg(format!("http://127.0.0.1:{client}"))
            .arg("--advertise-client-urls")
            .arg(format!("http://127.0.0.1:{client}"))
            .arg("--listen-peer-urls")
            .arg(format!("http://127.0.0.1:{peer}"))
            .args(["--log-level", "error"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let etcd = Etcd(child, client);
        let start = Instant::now();
        while etcd
            .post("/v3/kv/range", json!({ "key": b64(b"-") }))
            .is_err()
        {
            assert!(
                start.elapsed() < Duration::from_secs(20),
                "etcd did not start"
            );
            std::thread::sleep(Duration::from_millis(100));
        }
        Some(etcd)
    }

    fn post(&self, path: &str, body: Value) -> std::io::Result<Value> {
        let mut s = TcpStream::connect(("127.0.0.1", self.1))?;
        let body = body.to_string();
        write!(
            s,
            "POST {path} HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )?;
        let mut out = String::new();
        s.read_to_string(&mut out)?;
        let json = out.split("\r\n\r\n").nth(1).unwrap_or("");
        serde_json::from_str(json).map_err(std::io::Error::other)
    }

    fn put(&self, key: &str, value: u64) {
        self.post(
            "/v3/kv/put",
            json!({ "key": b64(key.as_bytes()), "value": b64(value.to_string().as_bytes()) }),
        )
        .unwrap();
    }
}

impl Drop for Etcd {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn num(v: &Value) -> u64 {
    v.as_str().map_or(0, |s| s.parse().unwrap())
}

impl Versioned for Etcd {
    type Key = String;
    type Value = u64;
    type Error = std::io::Error;

    async fn read(
        &self,
        key: &String,
        rev: Option<u64>,
    ) -> std::io::Result<(Option<u64>, u64, u64)> {
        let mut req = json!({ "key": b64(key.as_bytes()) });
        if let Some(r) = rev {
            req["revision"] = json!(r.to_string());
        }
        let r = self.post("/v3/kv/range", req)?;
        let kv = &r["kvs"][0];
        let value = kv["value"]
            .as_str()
            .map(|v| String::from_utf8(unb64(v)).unwrap().parse().unwrap());
        Ok((
            value,
            num(&kv["mod_revision"]),
            num(&r["header"]["revision"]),
        ))
    }

    async fn commit_if(
        &self,
        unchanged: &[(String, u64)],
        writes: &[(String, u64)],
    ) -> std::io::Result<bool> {
        let compare: Vec<Value> = unchanged
            .iter()
            .map(|(k, rev)| json!({ "key": b64(k.as_bytes()), "target": "MOD", "result": "EQUAL", "mod_revision": rev.to_string() }))
            .collect();
        let success: Vec<Value> = writes
            .iter()
            .map(|(k, v)| json!({ "request_put": { "key": b64(k.as_bytes()), "value": b64(v.to_string().as_bytes()) } }))
            .collect();
        let r = self.post(
            "/v3/kv/txn",
            json!({ "compare": compare, "success": success }),
        )?;
        Ok(r["succeeded"].as_bool().unwrap_or(false))
    }
}

/// The region `let n = get(k); put(k, n + 1)`, with another client writing 5 to `k` between the
/// read and the moment. `guarded: false` commits without the check.
fn increment_with_interference(etcd: &Etcd, guarded: bool) -> bool {
    let key = format!("counter-{guarded}");
    etcd.put(&key, 0);
    block_on(async {
        let mut region = Snapshot::new(etcd);
        let n = region.get(&key).await.unwrap().unwrap();
        etcd.put(&key, 5); // another client
        region.put(key.clone(), n + 1);
        if guarded {
            region.commit().await.unwrap()
        } else {
            etcd.commit_if(&[], &[(key.clone(), n + 1)]).await.unwrap()
        }
    })
}

fn etcd() -> Option<Etcd> {
    let e = Etcd::start();
    if e.is_none() && std::env::var("PSYNC_ETCD").as_deref() == Ok("required") {
        panic!("etcd not on PATH");
    }
    e
}

#[test]
fn unguarded_loses_the_other_write() {
    let Some(etcd) = etcd() else { return };
    assert!(increment_with_interference(&etcd, false));
    let (v, _, _) = block_on(etcd.read(&"counter-false".into(), None)).unwrap();
    assert_eq!(v, Some(1), "the other client's 5 is lost");
}

#[test]
fn guarded_refuses_and_replay_counts_it() {
    let Some(etcd) = etcd() else { return };
    assert!(
        !increment_with_interference(&etcd, true),
        "the moment sees the other write"
    );
    let key: String = "counter-true".into();
    assert_eq!(
        block_on(etcd.read(&key, None)).unwrap().0,
        Some(5),
        "nothing was written"
    );
    // The replay, in program order.
    block_on(async {
        let mut region = Snapshot::new(&etcd);
        let n = region.get(&key).await.unwrap().unwrap();
        region.put(key.clone(), n + 1);
        assert!(region.commit().await.unwrap());
    });
    assert_eq!(block_on(etcd.read(&key, None)).unwrap().0, Some(6));
}

#[test]
fn reads_see_the_regions_own_writes() {
    let Some(etcd) = etcd() else { return };
    etcd.put("own", 1);
    block_on(async {
        let mut region = Snapshot::new(&etcd);
        region.put("own".into(), 2);
        assert_eq!(region.get(&"own".into()).await.unwrap(), Some(2));
        assert!(region.commit().await.unwrap());
    });
}
