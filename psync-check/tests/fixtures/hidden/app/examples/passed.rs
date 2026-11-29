//! Runs `app::passed::log_twice` on two files, on one file through a symlink, and on one file
//! through `..`, in the directory given. Prints, per case, the most calls at once and the text.

use std::sync::atomic::Ordering::SeqCst;

fn main() {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("a directory"));
    let (x, y) = (dir.join("a").join("x"), dir.join("a").join("y"));
    std::fs::create_dir_all(dir.join("a")).unwrap();
    std::os::unix::fs::symlink(&x, dir.join("link")).unwrap();
    let cases = [
        ("distinct", x.clone(), y.clone()),
        ("symlink", x.clone(), dir.join("link")),
        ("dotdot", x.clone(), dir.join("a").join("..").join("a").join("x")),
    ];
    for (name, a, b) in cases {
        std::fs::write(&x, "").unwrap();
        std::fs::write(&y, "").unwrap();
        app::passed::PEAK.store(0, SeqCst);
        app::passed::log_twice(&a, &b).unwrap();
        let text = std::fs::read_to_string(&x).unwrap() + "|" + &std::fs::read_to_string(&y).unwrap();
        println!("{name} peak={} text={text}", app::passed::PEAK.load(SeqCst));
    }
}
