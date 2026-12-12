//! A stand-in for `tokio::sync::mpsc`: what is sent waits for a receiver, as it would for the
//! task that holds it.

pub mod sync {
    pub mod mpsc {
        use std::sync::{Arc, Mutex};

        /// The sending half of a channel.
        pub struct Sender<T>(Arc<Mutex<Vec<T>>>);
        /// The receiving half.
        pub struct Receiver<T>(Arc<Mutex<Vec<T>>>);

        pub fn channel<T>(_buffer: usize) -> (Sender<T>, Receiver<T>) {
            let queue = Arc::new(Mutex::new(Vec::new()));
            (Sender(queue.clone()), Receiver(queue))
        }

        impl<T> Sender<T> {
            pub async fn send(&self, value: T) -> Result<(), T> {
                self.0.lock().unwrap().push(value);
                Ok(())
            }
        }

        impl<T> Receiver<T> {
            pub fn try_recv(&mut self) -> Option<T> {
                let mut q = self.0.lock().unwrap();
                (!q.is_empty()).then(|| q.remove(0))
            }
        }
    }
}
