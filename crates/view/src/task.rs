//! What goes on by itself while the app is used: it waits in the thread of the
//! windows, or works in others.

use crate::app::{App, AppContext, Shared};
use crate::channel::oneshot;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::pin::Pin;
use std::rc::{Rc, Weak};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Wake, Waker};
use std::time::Duration;

type Work = Pin<Box<dyn Future<Output = ()>>>;

/// What the other threads see of the jobs of one.
#[derive(Default)]
struct Bell {
    /// The jobs that can go on.
    ready: Mutex<Vec<u64>>,
    /// The thread of the windows was told.
    told: AtomicBool,
    /// Threads that are working for a task.
    busy: AtomicUsize,
}

impl Bell {
    fn ready(&self) -> MutexGuard<'_, Vec<u64>> {
        self.ready.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn ring(&self) {
        if !self.told.swap(true, Ordering::AcqRel) && gui::on_main_thread(|| _ = run_ready()).is_err() {
            // There is no loop yet: whoever is there runs them.
            self.told.store(false, Ordering::Release);
        }
    }
}

#[derive(Default)]
struct Jobs {
    bell: Arc<Bell>,
    /// Empty while it is being run.
    all: RefCell<HashMap<u64, Option<Work>>>,
    next: Cell<u64>,
    app: RefCell<Weak<RefCell<App>>>,
    after: RefCell<Vec<Box<dyn FnOnce()>>>,
}

thread_local! {
    static JOBS: Jobs = Jobs::default();
}

struct Job(u64, Arc<Bell>);

impl Wake for Job {
    fn wake(self: Arc<Self>) {
        self.1.ready().push(self.0);
        self.1.ring();
    }
}

fn bell() -> Arc<Bell> {
    JOBS.with(|j| j.bell.clone())
}

/// The thread of the windows has something to do when it can.
pub(crate) fn wake_up() {
    bell().ring();
}

pub(crate) fn serve(app: &Shared) {
    JOBS.with(|j| *j.app.borrow_mut() = Rc::downgrade(app));
}

/// When nobody holds the app any more, as it may be called back.
pub(crate) fn after(f: impl FnOnce() + 'static) {
    JOBS.with(|j| j.after.borrow_mut().push(Box::new(f)));
    wake_up();
}

/// Runs what can go on until it has to wait again. Whether something ran.
pub(crate) fn run_ready() -> bool {
    let bell = bell();
    bell.told.store(false, Ordering::Release);
    let mut some = false;
    loop {
        if JOBS.with(|j| j.app.borrow().upgrade()).is_some_and(|a| a.try_borrow_mut().is_err()) {
            // Someone has it: whoever that is comes back here.
            return some;
        }
        let after = JOBS.with(|j| std::mem::take(&mut *j.after.borrow_mut()));
        let ready = std::mem::take(&mut *bell.ready());
        if after.is_empty() && ready.is_empty() {
            return some;
        }
        some = true;
        after.into_iter().for_each(|f| f());
        for id in ready {
            let work = JOBS.with(|j| j.all.borrow_mut().get_mut(&id).and_then(Option::take));
            let Some(mut work) = work else { continue };
            let waker = Waker::from(Arc::new(Job(id, bell.clone())));
            let over = work.as_mut().poll(&mut Context::from_waker(&waker)).is_ready();
            let left = JOBS.with(|j| {
                let mut all = j.all.borrow_mut();
                if over {
                    all.remove(&id);
                    return Some(work);
                }
                // It may have been dropped by itself.
                match all.get_mut(&id) {
                    Some(place) => {
                        *place = Some(work);
                        None
                    }
                    None => Some(work),
                }
            });
            drop(left);
        }
    }
}

/// Nothing goes on any more.
pub(crate) fn end() {
    let all = JOBS.with(|j| (j.all.take(), j.after.take()));
    drop(all);
}

/// Whether some thread works for a task: more may come by itself.
pub(crate) fn busy() -> bool {
    bell().busy.load(Ordering::Acquire) > 0
}

struct Out<R> {
    value: Option<R>,
    waiting: Option<Waker>,
}

/// Something that goes on. It ends when this is dropped, unless it is let go
/// with [`Task::detach`].
#[must_use = "it ends when it is dropped"]
pub struct Task<R>(Kind<R>);

enum Kind<R> {
    Ready(Option<R>),
    Job { id: u64, out: Rc<RefCell<Out<R>>> },
    Thread(oneshot::Receiver<R>),
}

impl<R> Unpin for Task<R> {}

impl<R> Task<R> {
    pub fn ready(v: R) -> Self {
        Self(Kind::Ready(Some(v)))
    }
    /// It goes on until its end.
    pub fn detach(mut self) {
        self.0 = match std::mem::replace(&mut self.0, Kind::Ready(None)) {
            Kind::Job { out, .. } => Kind::Job { id: 0, out },
            k => k,
        };
    }
}

impl<R> Drop for Task<R> {
    fn drop(&mut self) {
        if let Kind::Job { id, .. } = &self.0 {
            let work = JOBS.try_with(|j| j.all.try_borrow_mut().ok().and_then(|mut a| a.remove(id)));
            drop(work);
        }
    }
}

impl<R> Future for Task<R> {
    type Output = R;
    fn poll(mut self: Pin<&mut Self>, cx: &mut Context) -> Poll<R> {
        match &mut self.0 {
            Kind::Ready(v) => v.take().map_or(Poll::Pending, Poll::Ready),
            Kind::Job { out, .. } => {
                let mut out = out.borrow_mut();
                match out.value.take() {
                    Some(v) => Poll::Ready(v),
                    None => {
                        out.waiting = Some(cx.waker().clone());
                        Poll::Pending
                    }
                }
            }
            // The thread broke: nothing will come.
            Kind::Thread(r) => match Pin::new(r).poll(cx) {
                Poll::Ready(Ok(v)) => Poll::Ready(v),
                _ => Poll::Pending,
            },
        }
    }
}

pub(crate) fn spawn<R: 'static>(f: impl Future<Output = R> + 'static) -> Task<R> {
    let out = Rc::new(RefCell::new(Out { value: None, waiting: None }));
    let to = out.clone();
    let work = Box::pin(async move {
        let v = f.await;
        let waiting = {
            let mut to = to.borrow_mut();
            to.value = Some(v);
            to.waiting.take()
        };
        waiting.into_iter().for_each(Waker::wake);
    });
    let id = JOBS.with(|j| {
        j.next.set(j.next.get() + 1);
        j.all.borrow_mut().insert(j.next.get(), Some(work));
        j.next.get()
    });
    Arc::new(Job(id, bell())).wake();
    Task(Kind::Job { id, out })
}

struct Working(Arc<Bell>);

impl Drop for Working {
    fn drop(&mut self) {
        self.0.busy.fetch_sub(1, Ordering::AcqRel);
    }
}

pub(crate) fn background<R: Send + 'static>(f: impl Future<Output = R> + Send + 'static) -> Task<R> {
    let (tx, rx) = oneshot::channel();
    let working = Working(bell());
    working.0.busy.fetch_add(1, Ordering::AcqRel);
    let work = move || {
        let _working = working;
        let _ = tx.send(block_on(f));
    };
    // If there can be no more threads its end is dropped, as if it broke.
    let _ = std::thread::Builder::new().name("work".into()).spawn(work);
    Task(Kind::Thread(rx))
}

struct Parked(std::thread::Thread, AtomicBool);

impl Wake for Parked {
    fn wake(self: Arc<Self>) {
        self.1.store(true, Ordering::Release);
        self.0.unpark();
    }
}

/// Waits for it in this thread, which does nothing else.
pub fn block_on<R>(f: impl Future<Output = R>) -> R {
    let mut f = std::pin::pin!(f);
    let parked = Arc::new(Parked(std::thread::current(), AtomicBool::new(false)));
    let waker = Waker::from(parked.clone());
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut Context::from_waker(&waker)) {
            return v;
        }
        while !parked.1.swap(false, Ordering::AcqRel) {
            std::thread::park();
        }
    }
}

#[derive(Clone, Copy)]
pub struct BackgroundExecutor;

impl BackgroundExecutor {
    /// What time it is for the app: in a [`crate::stage::Stage`], the one it
    /// says.
    pub fn now(&self) -> std::time::Instant {
        gui::timer::now()
    }
    /// Ends after that long. Only from the thread of the windows.
    pub fn timer(&self, after: Duration) -> Task<()> {
        let (tx, rx) = oneshot::channel();
        gui::Timer::once(after, move || _ = tx.send(()));
        Task(Kind::Thread(rx))
    }
    pub fn spawn<R: Send + 'static>(&self, f: impl Future<Output = R> + Send + 'static) -> Task<R> {
        background(f)
    }
}

/// The app for what goes on by itself: it can be over at any time.
#[derive(Clone)]
pub struct AsyncApp(Weak<RefCell<App>>);

impl AsyncApp {
    pub(crate) fn new(app: Weak<RefCell<App>>) -> Self {
        Self(app)
    }
    pub fn background_executor(&self) -> BackgroundExecutor {
        BackgroundExecutor
    }
    pub fn background_spawn<R: Send + 'static>(&self, f: impl Future<Output = R> + Send + 'static) -> Task<R> {
        background(f)
    }
    pub fn spawn<R: 'static>(&self, f: impl AsyncFnOnce(&mut AsyncApp) -> R + 'static) -> Task<R> {
        let mut cx = self.clone();
        spawn(async move { f(&mut cx).await })
    }
    pub fn update<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> R {
        self.with_app(f).unwrap_or_else(|| panic!("the app is over"))
    }
}

impl AppContext for AsyncApp {
    fn with_app<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> Option<R> {
        let app = self.0.upgrade()?;
        let r = app.borrow_mut().change(f);
        Some(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn until(done: impl Fn() -> bool) {
        let end = std::time::Instant::now() + Duration::from_secs(10);
        while !done() {
            assert!(std::time::Instant::now() < end, "it never ended");
            if !run_ready() {
                std::thread::sleep(Duration::from_millis(1));
            }
        }
    }

    #[test]
    fn jobs_wait_for_threads_and_can_be_stopped() {
        let app = App::start();
        serve(&app);
        let seen = Rc::new(RefCell::new(Vec::new()));
        let s = seen.clone();
        let counter = app.borrow_mut().new(|_| 1);
        let of = counter.clone();
        let task = app.borrow().spawn(async move |cx| {
            let v = cx.background_spawn(async { 20 + 1 }).await;
            of.update(cx, |c, _| *c = v);
            s.borrow_mut().push(v);
            v * 2
        });
        let s = seen.clone();
        let after = app.borrow().spawn(async move |_| {
            let v = task.await;
            s.borrow_mut().push(v);
        });
        after.detach();
        let s = seen.clone();
        drop(app.borrow().spawn(async move |_| s.borrow_mut().push(99)));
        until(|| seen.borrow().len() == 2);
        run_ready();
        assert_eq!(*seen.borrow(), [21, 42]);
        assert_eq!(*counter.read(&app.borrow()), 21);
    }

    #[test]
    fn a_job_can_drop_its_own_task() {
        let app = App::start();
        let place: Rc<RefCell<Option<Task<()>>>> = Rc::default();
        let (p, over) = (place.clone(), Rc::new(Cell::new(false)));
        let o = over.clone();
        *place.borrow_mut() = Some(app.borrow().spawn(async move |_| {
            p.borrow_mut().take();
            o.set(true);
        }));
        until(|| over.get());
        run_ready();
        JOBS.with(|j| assert!(j.all.borrow().is_empty()));
    }
}
