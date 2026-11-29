//! `psync::snapshot` against a real etcd (its JSON gateway): an increment whose key another client
//! writes between the read and the moment. Unguarded, the other write is lost; guarded, the
//! commit is refused and the replay in program order gives the right value.
//!
//! Needs `etcd` on PATH (pinned: `nix-shell -p etcd_3_5`, 3.5.33). Skipped without it, unless
//! `PSYNC_ETCD=required`.
use psync::snapshot::{Kv, Snapshot, Versioned};
use serde_json::{Value, json};
use std::{
    cell::{Cell, RefCell},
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

/// A throwaway etcd on free ports, killed on drop. `.2`: another client's writes, made right after
/// the next read of one of the trigger keys. `.3`: commits refused so far.
struct Etcd(Child, u16, Hook, Cell<u32>);

type Hook = RefCell<Option<(Vec<String>, Vec<(String, u64)>)>>;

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
        let etcd = Etcd(child, client, RefCell::new(None), Cell::new(0));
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

    fn set(&self, key: &str, value: u64) {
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

    async fn read(&self, key: &String) -> std::io::Result<(Option<u64>, u64)> {
        let r = self.post("/v3/kv/range", json!({ "key": b64(key.as_bytes()) }))?;
        if self
            .2
            .borrow()
            .as_ref()
            .is_some_and(|(on, _)| on.contains(key))
        {
            for (k, v) in self.2.take().unwrap().1 {
                self.set(&k, v);
            }
        }
        let kv = &r["kvs"][0];
        let value = kv["value"]
            .as_str()
            .map(|v| String::from_utf8(unb64(v)).unwrap().parse().unwrap());
        Ok((value, num(&kv["mod_revision"])))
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
        let ok = r["succeeded"].as_bool().unwrap_or(false);
        self.3.set(self.3.get() + !ok as u32);
        Ok(ok)
    }
}

/// The region `let n = get(k); put(k, n + 1)`, with another client writing 5 to `k` between the
/// read and the moment. `guarded: false` commits without the check.
fn increment_with_interference(etcd: &Etcd, guarded: bool) -> bool {
    let key = format!("counter-{guarded}");
    etcd.set(&key, 0);
    block_on(async {
        let region = Snapshot::new(etcd);
        let n = region.get(&key).await.unwrap().unwrap();
        etcd.set(&key, 5); // another client
        region.put(key.clone(), n + 1).await.unwrap();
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
    let (v, _) = block_on(etcd.read(&"counter-false".into())).unwrap();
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
        block_on(etcd.read(&key)).unwrap().0,
        Some(5),
        "nothing was written"
    );
    // The replay, in program order.
    block_on(async {
        let region = Snapshot::new(&etcd);
        let n = region.get(&key).await.unwrap().unwrap();
        region.put(key.clone(), n + 1).await.unwrap();
        assert!(region.commit().await.unwrap());
    });
    assert_eq!(block_on(etcd.read(&key)).unwrap().0, Some(6));
}

#[test]
fn reads_see_the_regions_own_writes() {
    let Some(etcd) = etcd() else { return };
    etcd.set("own", 1);
    block_on(async {
        let region = Snapshot::new(&etcd);
        region.put("own".into(), 2).await.unwrap();
        assert_eq!(region.get(&"own".into()).await.unwrap(), Some(2));
        assert!(region.commit().await.unwrap());
    });
}

/// The increment as an application writes it, against any `Kv`; psync runs it on a snapshot.
#[psync::graph(snapshot(kv))]
async fn increment(kv: &Etcd, key: &String) -> std::io::Result<u64> {
    let n = kv.get(key).await?.unwrap_or(0);
    kv.put(key.clone(), n + 1).await?;
    Ok(n + 1)
}

/// Two independent reads, which psync overlaps on the snapshot.
#[psync::graph(snapshot(kv))]
async fn sum(kv: &Etcd, a: &String, b: &String) -> std::io::Result<u64> {
    let x = kv.get(a).await?.unwrap_or(0);
    let y = kv.get(b).await?.unwrap_or(0);
    Ok(x + y)
}

#[test]
fn generated_region_replays_when_another_client_writes() {
    let Some(etcd) = etcd() else { return };
    let key: String = "generated".into();
    etcd.set(&key, 0);
    *etcd.2.borrow_mut() = Some((vec![key.clone()], vec![(key.clone(), 5)]));
    assert_eq!(
        block_on(increment(&etcd, &key)).unwrap(),
        6,
        "the replay saw the other write"
    );
    assert_eq!(block_on(etcd.read(&key)).unwrap().0, Some(6));
    // Without interference the first attempt commits.
    assert_eq!(block_on(increment(&etcd, &key)).unwrap(), 7);
}

#[test]
fn generated_reads_overlap() {
    let Some(etcd) = etcd() else { return };
    etcd.set("x", 2);
    etcd.set("y", 3);
    assert_eq!(block_on(sum(&etcd, &"x".into(), &"y".into())).unwrap(), 5);
}

/// Read-only: two reads the macro overlaps (message passing's reader).
#[psync::graph(snapshot(kv))]
async fn pair(kv: &Etcd, a: &String, b: &String) -> std::io::Result<(u64, u64)> {
    let x = kv.get(a).await?.unwrap_or(0);
    let y = kv.get(b).await?.unwrap_or(0);
    Ok((x, y))
}

#[test]
fn read_only_region_is_validated() {
    let Some(etcd) = etcd() else { return };
    let (a, b): (String, String) = ("mp-a".into(), "mp-b".into());
    etcd.set(&a, 0);
    etcd.set(&b, 0);
    // The writer (`put B; put A`) runs right after the region's first read, whichever it is.
    *etcd.2.borrow_mut() = Some((
        vec![a.clone(), b.clone()],
        vec![(b.clone(), 1), (a.clone(), 1)],
    ));
    let seen = block_on(pair(&etcd, &a, &b)).unwrap();
    assert_eq!(
        etcd.3.get(),
        1,
        "the commit ran with no writes, and was refused"
    );
    assert_eq!(
        seen,
        (1, 1),
        "the replay saw both writes, never A new with B old"
    );
    // Undisturbed, the read-only region commits first time.
    assert_eq!(block_on(pair(&etcd, &a, &b)).unwrap(), (1, 1));
    assert_eq!(etcd.3.get(), 1);
}
