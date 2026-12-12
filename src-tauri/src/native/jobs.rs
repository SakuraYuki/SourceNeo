use super::*;
use std::sync::{mpsc, Mutex, Weak};

type Work = Box<dyn FnOnce(&Service) + Send>;
type Reply = Box<dyn FnOnce(&mut Desktop) + Send>;

pub struct Jobs {
    queue: mpsc::Sender<Work>,
    replies: mpsc::Sender<Reply>,
    pub inbox: mpsc::Receiver<Reply>,
    pub waker: Waker,
}

impl Jobs {
    pub fn new(service: Arc<Service>) -> Self {
        let (queue, receiver) = mpsc::channel::<Work>();
        let receiver = Arc::new(Mutex::new(receiver));
        // Service limits concurrent Git processes to three. Leave one worker for
        // file dialogs' results, loading settings and other local requests.
        for _ in 0..4 {
            let (receiver, service) = (receiver.clone(), service.clone());
            std::thread::spawn(move || loop {
                let work = receiver.lock().unwrap().recv();
                match work {
                    Ok(work) => work(&service),
                    Err(_) => break,
                }
            });
        }
        let (replies, inbox) = mpsc::channel();
        Self {
            queue,
            inbox,
            replies,
            waker: Waker::new(|| {}),
        }
    }

    pub fn run<T: Send + 'static>(
        &self,
        work: impl FnOnce(&Service) -> Result<T> + Send + 'static,
        finish: impl FnOnce(&mut Desktop, Result<T>) + Send + 'static,
    ) {
        self.submit(None, work, finish);
    }

    // Only the current view holds a strong reference. Replacing it skips
    // obsolete reads still in the queue, including rapid keyboard navigation.
    // Writes always use run() and are never discarded.
    pub fn read_latest<T: Send + 'static>(
        &self,
        current: &mut Arc<()>,
        work: impl FnOnce(&Service) -> Result<T> + Send + 'static,
        finish: impl FnOnce(&mut Desktop, Result<T>) + Send + 'static,
    ) {
        *current = Arc::default();
        self.submit(Some(Arc::downgrade(current)), work, finish);
    }

    fn submit<T: Send + 'static>(
        &self,
        current: Option<Weak<()>>,
        work: impl FnOnce(&Service) -> Result<T> + Send + 'static,
        finish: impl FnOnce(&mut Desktop, Result<T>) + Send + 'static,
    ) {
        let (out, wake) = (self.replies.clone(), self.waker.clone());
        self.queue
            .send(Box::new(move |service| {
                let obsolete = move || current.as_ref().is_some_and(|c| c.strong_count() == 0);
                if obsolete() {
                    return;
                }
                let result = work(service);
                let reply: Reply = Box::new(move |app| {
                    if !obsolete() {
                        finish(app, result);
                    }
                });
                if out.send(reply).is_ok() {
                    wake.wake();
                }
            }))
            .expect("后台工作线程已退出");
    }
}

#[test]
fn obsolete_previews_never_start_git_and_running_reads_cannot_replace_a_new_file() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Barrier,
    };
    let temp = tempfile::tempdir().unwrap();
    let service = Service::new(temp.path().join("repositories.json")).unwrap();
    let mut app = Desktop::new(Arc::new(service), Preferences::default());
    let gate = Arc::new(Barrier::new(5));
    let calls = Arc::new(AtomicUsize::new(0));
    let mut current = Arc::default();
    // Keep all workers busy so only the final queued read may start.
    for _ in 0..4 {
        let gate = gate.clone();
        app.jobs.run(
            move |_| {
                gate.wait();
                Ok(())
            },
            |_, _| {},
        );
    }
    for i in 0..12 {
        let count = calls.clone();
        app.jobs.read_latest(
            &mut current,
            move |_| {
                count.fetch_add(1, Ordering::Relaxed);
                Ok(i)
            },
            |app, result| app.search = result.unwrap().to_string(),
        );
    }
    gate.wait();
    for _ in 0..5 {
        let done = app.jobs.inbox.recv_timeout(Duration::from_secs(5)).unwrap();
        done(&mut app);
    }
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(app.search, "11");
    app.jobs.read_latest(
        &mut current,
        |_| Ok(()),
        |_, _| panic!("obsolete UI update"),
    );
    let done = app.jobs.inbox.recv_timeout(Duration::from_secs(5)).unwrap();
    drop(current);
    done(&mut app);
}
