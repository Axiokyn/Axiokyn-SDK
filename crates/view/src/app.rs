//! What an app has: its entities, who listens to them, its windows. An entity
//! is any value the app keeps, seen through an [`Entity`]; what is told about
//! it goes out when the change that is being made is over.

use crate::events::{FocusHandle, FocusId};
use crate::task::{self, AsyncApp, Task};
use crate::window::Window;
use std::any::{Any, TypeId, type_name};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::marker::PhantomData;
use std::ops::{Deref, DerefMut};
use std::rc::{Rc, Weak};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct EntityId(pub(crate) u64);

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct WindowId(pub(crate) u64);

/// Something there is one of for all the app.
pub trait Global: 'static {}

/// The entity tells its listeners things of this type.
pub trait EventEmitter<E: 'static>: 'static {}

/// While there is one, the entity goes on.
struct Token {
    id: EntityId,
    gone: Rc<RefCell<Vec<EntityId>>>,
}

impl Drop for Token {
    fn drop(&mut self) {
        self.gone.borrow_mut().push(self.id);
    }
}

pub struct Entity<T> {
    token: Rc<Token>,
    of: PhantomData<fn(T)>,
}

pub struct WeakEntity<T> {
    id: EntityId,
    token: Weak<Token>,
    of: PhantomData<fn(T)>,
}

impl<T> Clone for Entity<T> {
    fn clone(&self) -> Self {
        Self { token: self.token.clone(), of: PhantomData }
    }
}
impl<T> Clone for WeakEntity<T> {
    fn clone(&self) -> Self {
        Self { id: self.id, token: self.token.clone(), of: PhantomData }
    }
}
impl<T> PartialEq for Entity<T> {
    fn eq(&self, o: &Self) -> bool {
        self.token.id == o.token.id
    }
}
impl<T> Eq for Entity<T> {}
impl<T> std::fmt::Debug for Entity<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}#{}", type_name::<T>(), self.token.id.0)
    }
}

/// What was asked for is not there any more.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Gone;

impl std::fmt::Display for Gone {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("it is not there any more")
    }
}
impl std::error::Error for Gone {}

impl<T: 'static> Entity<T> {
    pub fn entity_id(&self) -> EntityId {
        self.token.id
    }
    pub fn downgrade(&self) -> WeakEntity<T> {
        WeakEntity { id: self.token.id, token: Rc::downgrade(&self.token), of: PhantomData }
    }

    /// Panics while it is being changed.
    pub fn read<'a>(&self, cx: &'a App) -> &'a T {
        let value = cx.entities.get(&self.token.id).and_then(|e| e.as_deref()).and_then(|e| e.downcast_ref());
        value.unwrap_or_else(|| panic!("{self:?} is being changed"))
    }
    pub fn read_with<R>(&self, cx: &mut impl AppContext, f: impl FnOnce(&T, &App) -> R) -> R {
        cx.with_app(|cx| f(self.read(cx), cx)).unwrap_or_else(|| panic!("the app is over"))
    }

    pub fn update<R>(&self, cx: &mut impl AppContext, f: impl FnOnce(&mut T, &mut Context<T>) -> R) -> R {
        cx.with_app(|cx| cx.update_entity(self, f)).unwrap_or_else(|| panic!("the app is over"))
    }
}

impl<T: 'static> WeakEntity<T> {
    pub fn entity_id(&self) -> EntityId {
        self.id
    }
    pub fn upgrade(&self) -> Option<Entity<T>> {
        self.token.upgrade().map(|token| Entity { token, of: PhantomData })
    }
    pub fn update<R>(&self, cx: &mut impl AppContext, f: impl FnOnce(&mut T, &mut Context<T>) -> R) -> Result<R, Gone> {
        let e = self.upgrade().ok_or(Gone)?;
        cx.with_app(|cx| cx.update_entity(&e, f)).ok_or(Gone)
    }
    pub fn read_with<R>(&self, cx: &mut impl AppContext, f: impl FnOnce(&T, &App) -> R) -> Result<R, Gone> {
        let e = self.upgrade().ok_or(Gone)?;
        cx.with_app(|cx| f(e.read(cx), cx)).ok_or(Gone)
    }
}

/// Where the app is reached from.
pub trait AppContext {
    /// `None` if the app is over.
    fn with_app<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> Option<R>;

    fn new<T: 'static>(&mut self, build: impl FnOnce(&mut Context<T>) -> T) -> Entity<T> {
        self.with_app(|cx| cx.make(build)).unwrap_or_else(|| panic!("the app is over"))
    }
}

/// While it is kept, what was asked to be heard is heard.
#[must_use = "what is heard ends when it is dropped"]
pub struct Subscription(Option<(Rc<Cell<bool>>, Rc<Cell<bool>>)>);

impl Subscription {
    /// Until the app or what it listens to ends.
    pub fn detach(mut self) {
        self.0 = None;
    }
}

impl Drop for Subscription {
    fn drop(&mut self) {
        if let Some((alive, some_died)) = self.0.take() {
            alive.set(false);
            some_died.set(true);
        }
    }
}

struct Listener<F: ?Sized> {
    /// It hears only what is told after this.
    from: u64,
    alive: Rc<Cell<bool>>,
    call: Rc<RefCell<F>>,
}

impl<F: ?Sized> Clone for Listener<F> {
    fn clone(&self) -> Self {
        Self { from: self.from, alive: self.alive.clone(), call: self.call.clone() }
    }
}

type Listeners<F> = HashMap<EntityId, Vec<Listener<F>>>;
/// They answer whether they want to go on.
type OnNotify = dyn FnMut(&mut App) -> bool;
type OnEvent = dyn FnMut(&dyn Any, &mut App) -> bool;
type OnRelease = dyn FnMut(&mut dyn Any, &mut App) -> bool;
type OnWindow = dyn FnMut(&mut App, WindowId) -> bool;

enum Effect {
    Notify(EntityId),
    Emit(EntityId, TypeId, Box<dyn Any>),
    Defer(Box<dyn FnOnce(&mut App)>),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum WindowAppearance {
    #[default]
    Light,
    Dark,
    VibrantLight,
    VibrantDark,
}

/// What a window can tell those who listen.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum WindowNews {
    Appearance,
    Activation,
}

pub struct App {
    pub(crate) me: Weak<RefCell<App>>,
    entities: HashMap<EntityId, Option<Box<dyn Any>>>,
    gone: Rc<RefCell<Vec<EntityId>>>,
    next: u64,
    globals: HashMap<TypeId, Box<dyn Any>>,
    pub(crate) windows: BTreeMap<WindowId, Option<Box<Window>>>,

    on_notify: Listeners<OnNotify>,
    on_event: HashMap<TypeId, Listeners<OnEvent>>,
    on_release: Listeners<OnRelease>,
    on_closed: Vec<Listener<OnWindow>>,
    on_news: HashMap<WindowNews, Vec<Listener<OnWindow>>>,
    some_died: Rc<Cell<bool>>,

    effects: VecDeque<(u64, Effect)>,
    told: u64,
    to_notify: HashSet<EntityId>,
    depth: u32,

    pub(crate) reduce_motion: bool,
    pub(crate) appearance: WindowAppearance,
    /// What the mouse or a key is doing has been done: nobody else hears it.
    pub(crate) stopped: bool,
    pub(crate) texts: crate::text::Texts,
}

/// The app as everybody outside of it has it.
pub(crate) type Shared = Rc<RefCell<App>>;

impl App {
    pub(crate) fn start() -> Shared {
        // The fonts and the texts need the interface before there is a window.
        let _ = crate::design::select_language("");
        Rc::new_cyclic(|me| {
            RefCell::new(Self {
                me: me.clone(),
                entities: HashMap::new(),
                gone: Rc::default(),
                next: 0,
                globals: HashMap::new(),
                windows: BTreeMap::new(),
                on_notify: HashMap::new(),
                on_event: HashMap::new(),
                on_release: HashMap::new(),
                on_closed: Vec::new(),
                on_news: HashMap::new(),
                some_died: Rc::default(),
                effects: VecDeque::new(),
                told: 0,
                to_notify: HashSet::new(),
                depth: 0,
                reduce_motion: false,
                appearance: WindowAppearance::default(),
                stopped: false,
                texts: Default::default(),
            })
        })
    }

    /// Its windows and all it has go.
    pub(crate) fn end(&mut self) {
        drop(std::mem::take(&mut self.windows));
        drop(std::mem::take(&mut self.globals));
        drop((std::mem::take(&mut self.on_news), std::mem::take(&mut self.on_closed)));
    }

    pub(crate) fn id(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// Every change goes through here: what it tells is told when the last one
    /// that is being made ends.
    pub(crate) fn change<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> R {
        self.depth += 1;
        let r = f(self);
        if self.depth == 1 {
            self.flush();
        }
        self.depth -= 1;
        r
    }

    fn make<T: 'static>(&mut self, build: impl FnOnce(&mut Context<T>) -> T) -> Entity<T> {
        self.change(|cx| {
            let id = EntityId(cx.id());
            let e = Entity { token: Rc::new(Token { id, gone: cx.gone.clone() }), of: PhantomData };
            cx.entities.insert(id, None);
            let value = build(&mut Context { me: e.downgrade(), app: cx });
            cx.entities.insert(id, Some(Box::new(value)));
            e
        })
    }

    pub(crate) fn update_entity<T: 'static, R>(
        &mut self,
        e: &Entity<T>,
        f: impl FnOnce(&mut T, &mut Context<T>) -> R,
    ) -> R {
        self.change(|cx| {
            let id = e.token.id;
            let mut value = cx.entities.get_mut(&id).and_then(Option::take);
            let Some(t) = value.as_mut().and_then(|v| v.downcast_mut()) else { panic!("{e:?} is being changed") };
            let r = f(t, &mut Context { me: e.downgrade(), app: cx });
            cx.entities.insert(id, value);
            r
        })
    }

    pub(crate) fn update_window<R>(&mut self, id: WindowId, f: impl FnOnce(&mut Window, &mut App) -> R) -> Option<R> {
        self.change(|cx| {
            let mut w = cx.windows.get_mut(&id)?.take()?;
            let r = f(&mut w, cx);
            if w.over {
                cx.windows.remove(&id);
                w.shut(cx);
                cx.tell_closed(id);
            } else {
                cx.windows.insert(id, Some(w));
            }
            Some(r)
        })
    }

    fn effect(&mut self, e: Effect) {
        self.told += 1;
        self.effects.push_back((self.told, e));
    }

    fn flush(&mut self) {
        loop {
            self.release();
            let Some((at, effect)) = self.effects.pop_front() else { break };
            match effect {
                Effect::Notify(id) => {
                    self.to_notify.remove(&id);
                    self.windows.values_mut().flatten().for_each(|w| w.dirty());
                    let all = self.on_notify.get(&id).cloned().unwrap_or_default();
                    self.call(all, at, |f, cx| f(cx));
                }
                Effect::Emit(id, kind, event) => {
                    let all = self.on_event.get(&kind).and_then(|k| k.get(&id)).cloned().unwrap_or_default();
                    self.call(all, at, |f, cx| f(&*event, cx));
                }
                Effect::Defer(f) => f(self),
            }
        }
        if self.some_died.take() {
            self.sweep();
        }
    }

    fn call<F: ?Sized>(&mut self, all: Vec<Listener<F>>, at: u64, mut f: impl FnMut(&mut F, &mut App) -> bool) {
        for l in all {
            if l.from < at && l.alive.get() && !f(&mut l.call.borrow_mut(), self) {
                l.alive.set(false);
                self.some_died.set(true);
            }
        }
    }

    /// The listeners nobody wants any more. What they hold may end others.
    fn sweep(&mut self) {
        fn dead<F: ?Sized>(all: &mut Listeners<F>, out: &mut Vec<Box<dyn Any>>)
        where
            Listener<F>: 'static,
        {
            all.retain(|_, l| {
                l.extract_if(.., |l| !l.alive.get()).for_each(|l| out.push(Box::new(l)));
                !l.is_empty()
            });
        }
        let mut out = Vec::new();
        dead(&mut self.on_notify, &mut out);
        self.on_event.values_mut().for_each(|k| dead(k, &mut out));
        dead(&mut self.on_release, &mut out);
        for all in self.on_news.values_mut().chain([&mut self.on_closed]) {
            all.extract_if(.., |l| !l.alive.get()).for_each(|l| out.push(Box::new(l)));
        }
    }

    /// The entities nobody has any more.
    fn release(&mut self) {
        loop {
            let gone = std::mem::take(&mut *self.gone.borrow_mut());
            if gone.is_empty() {
                return;
            }
            for id in gone {
                let mut value = self.entities.remove(&id).flatten();
                self.on_notify.remove(&id);
                self.on_event.values_mut().for_each(|k| drop(k.remove(&id)));
                let last = self.on_release.remove(&id).unwrap_or_default();
                if let Some(v) = &mut value {
                    self.call(last, u64::MAX, |f, cx| f(&mut **v, cx));
                }
            }
        }
    }

    fn listener<F: ?Sized>(&self, call: Rc<RefCell<F>>) -> (Listener<F>, Subscription) {
        let alive = Rc::new(Cell::new(true));
        let sub = Subscription(Some((alive.clone(), self.some_died.clone())));
        (Listener { from: self.told, alive, call }, sub)
    }
    fn hear_notify(&mut self, id: EntityId, f: impl FnMut(&mut App) -> bool + 'static) -> Subscription {
        let (l, sub) = self.listener::<OnNotify>(Rc::new(RefCell::new(f)));
        self.on_notify.entry(id).or_default().push(l);
        sub
    }
    fn hear_event<E: 'static>(
        &mut self,
        id: EntityId,
        mut f: impl FnMut(&E, &mut App) -> bool + 'static,
    ) -> Subscription {
        let f = move |e: &dyn Any, cx: &mut App| e.downcast_ref().is_none_or(|e| f(e, cx));
        let (l, sub) = self.listener::<OnEvent>(Rc::new(RefCell::new(f)));
        self.on_event.entry(TypeId::of::<E>()).or_default().entry(id).or_default().push(l);
        sub
    }
    fn hear_release(&mut self, id: EntityId, f: impl FnMut(&mut dyn Any, &mut App) -> bool + 'static) -> Subscription {
        let (l, sub) = self.listener::<OnRelease>(Rc::new(RefCell::new(f)));
        self.on_release.entry(id).or_default().push(l);
        sub
    }

    /// The entity changed: whoever shows it is drawn again.
    pub fn notify(&mut self, id: EntityId) {
        if self.to_notify.insert(id) {
            self.effect(Effect::Notify(id));
            self.change(|_| {});
        }
    }
    fn emit<E: 'static>(&mut self, id: EntityId, e: E) {
        self.effect(Effect::Emit(id, TypeId::of::<E>(), Box::new(e)));
        self.change(|_| {});
    }
    /// When what is being done now is over.
    pub fn defer(&mut self, f: impl FnOnce(&mut App) + 'static) {
        self.effect(Effect::Defer(Box::new(f)));
        self.change(|_| {});
    }

    pub fn observe<W: 'static>(
        &mut self,
        e: &Entity<W>,
        mut f: impl FnMut(Entity<W>, &mut App) + 'static,
    ) -> Subscription {
        let of = e.downgrade();
        self.hear_notify(e.entity_id(), move |cx| of.upgrade().map(|e| f(e, cx)).is_some())
    }
    pub fn subscribe<W: EventEmitter<E>, E: 'static>(
        &mut self,
        e: &Entity<W>,
        mut f: impl FnMut(Entity<W>, &E, &mut App) + 'static,
    ) -> Subscription {
        let of = e.downgrade();
        self.hear_event(e.entity_id(), move |ev, cx| of.upgrade().map(|e| f(e, ev, cx)).is_some())
    }

    pub fn set_global<G: Global>(&mut self, g: G) {
        self.globals.insert(TypeId::of::<G>(), Box::new(g));
    }
    pub fn try_global<G: Global>(&self) -> Option<&G> {
        self.globals.get(&TypeId::of::<G>()).and_then(|g| g.downcast_ref())
    }
    pub fn has_global<G: Global>(&self) -> bool {
        self.try_global::<G>().is_some()
    }
    pub fn global<G: Global>(&self) -> &G {
        self.try_global().unwrap_or_else(|| panic!("there is no {}", type_name::<G>()))
    }
    pub fn global_mut<G: Global>(&mut self) -> &mut G {
        let g = self.globals.get_mut(&TypeId::of::<G>()).and_then(|g| g.downcast_mut());
        g.unwrap_or_else(|| panic!("there is no {}", type_name::<G>()))
    }
    pub fn default_global<G: Global + Default>(&mut self) -> &mut G {
        if !self.has_global::<G>() {
            self.set_global(G::default());
        }
        self.global_mut()
    }

    /// The app for what goes on by itself.
    pub fn to_async(&self) -> AsyncApp {
        AsyncApp::new(self.me.clone())
    }
    pub fn spawn<R: 'static>(&self, f: impl AsyncFnOnce(&mut AsyncApp) -> R + 'static) -> Task<R> {
        let mut cx = self.to_async();
        task::spawn(async move { f(&mut cx).await })
    }
    /// In another thread.
    pub fn background_spawn<R: Send + 'static>(&self, f: impl Future<Output = R> + Send + 'static) -> Task<R> {
        task::background(f)
    }
    pub fn background_executor(&self) -> task::BackgroundExecutor {
        task::BackgroundExecutor
    }

    /// Every window is drawn again.
    pub fn refresh_windows(&mut self) {
        self.windows.values_mut().flatten().for_each(|w| w.dirty());
        // One of them may be out, being changed.
        self.effects.push_back((
            self.told,
            Effect::Defer(Box::new(|cx| {
                cx.windows.values_mut().flatten().for_each(|w| w.dirty());
            })),
        ));
        self.change(|_| {});
    }
    pub fn windows(&self) -> Vec<WindowId> {
        self.windows.keys().copied().collect()
    }
    pub fn on_window_closed(&mut self, mut f: impl FnMut(&mut App, WindowId) + 'static) -> Subscription {
        let (l, sub) = self.listener::<OnWindow>(Rc::new(RefCell::new(move |cx: &mut App, id| {
            f(cx, id);
            true
        })));
        self.on_closed.push(l);
        sub
    }
    fn tell_closed(&mut self, id: WindowId) {
        self.defer(move |cx| {
            let all = cx.on_closed.clone();
            cx.call(all, u64::MAX, |f, cx| f(cx, id));
        });
    }
    pub(crate) fn tell_news(&mut self, news: WindowNews, id: WindowId) {
        self.defer(move |cx| {
            let all = cx.on_news.get(&news).cloned().unwrap_or_default();
            cx.call(all, u64::MAX, |f, cx| f(cx, id));
        });
    }

    /// Things that move get to where they go at once.
    pub fn set_reduce_motion(&mut self, on: bool) {
        self.reduce_motion = on;
    }
    pub fn reduces_motion(&self) -> bool {
        self.reduce_motion
    }
    pub fn window_appearance(&self) -> WindowAppearance {
        self.appearance
    }

    /// When nobody holds the app any more.
    pub(crate) fn later(&mut self, f: impl FnOnce() + 'static) {
        task::after(f);
    }

    /// What is around the element that hears it does not.
    pub fn stop_propagation(&mut self) {
        self.stopped = true;
    }
    /// It does, after all.
    pub fn propagate(&mut self) {
        self.stopped = false;
    }
    pub fn focus_handle(&mut self) -> FocusHandle {
        FocusHandle(Rc::new(FocusId(self.id())))
    }
}

impl AppContext for App {
    fn with_app<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> Option<R> {
        Some(f(self))
    }
}

/// The app while an entity is being changed.
pub struct Context<'a, T> {
    app: &'a mut App,
    me: WeakEntity<T>,
}

impl<T> Deref for Context<'_, T> {
    type Target = App;
    fn deref(&self) -> &App {
        self.app
    }
}
impl<T> DerefMut for Context<'_, T> {
    fn deref_mut(&mut self) -> &mut App {
        self.app
    }
}
impl<T> AppContext for Context<'_, T> {
    fn with_app<R>(&mut self, f: impl FnOnce(&mut App) -> R) -> Option<R> {
        Some(f(self.app))
    }
}

impl<T: 'static> Context<'_, T> {
    pub fn entity(&self) -> Entity<T> {
        self.me.upgrade().unwrap_or_else(|| panic!("nobody has this {}", type_name::<T>()))
    }
    pub fn weak_entity(&self) -> WeakEntity<T> {
        self.me.clone()
    }
    pub fn entity_id(&self) -> EntityId {
        self.me.id
    }

    /// Something of it changed.
    pub fn notify(&mut self) {
        self.app.notify(self.me.id);
    }
    pub fn emit<E: 'static>(&mut self, e: E)
    where
        T: EventEmitter<E>,
    {
        self.app.emit(self.me.id, e);
    }

    pub fn observe<W: 'static>(
        &mut self,
        e: &Entity<W>,
        mut f: impl FnMut(&mut T, Entity<W>, &mut Context<T>) + 'static,
    ) -> Subscription {
        let (me, of) = (self.me.clone(), e.downgrade());
        self.app.hear_notify(e.entity_id(), move |cx| {
            of.upgrade().is_some_and(|e| me.update(cx, |t, cx| f(t, e, cx)).is_ok())
        })
    }
    pub fn observe_in<W: 'static>(
        &mut self,
        e: &Entity<W>,
        w: &Window,
        mut f: impl FnMut(&mut T, Entity<W>, &mut Window, &mut Context<T>) + 'static,
    ) -> Subscription {
        let (me, of, w) = (self.me.clone(), e.downgrade(), w.id());
        self.app.hear_notify(e.entity_id(), move |cx| {
            let Some((e, me)) = of.upgrade().zip(me.upgrade()) else { return false };
            cx.update_window(w, |w, cx| me.update(cx, |t, cx| f(t, e, w, cx))).is_some() || cx.windows.contains_key(&w)
        })
    }
    pub fn subscribe<W: EventEmitter<E>, E: 'static>(
        &mut self,
        e: &Entity<W>,
        mut f: impl FnMut(&mut T, Entity<W>, &E, &mut Context<T>) + 'static,
    ) -> Subscription {
        let (me, of) = (self.me.clone(), e.downgrade());
        self.app.hear_event(e.entity_id(), move |ev, cx| {
            of.upgrade().is_some_and(|e| me.update(cx, |t, cx| f(t, e, ev, cx)).is_ok())
        })
    }
    pub fn subscribe_in<W: EventEmitter<E>, E: 'static>(
        &mut self,
        e: &Entity<W>,
        w: &Window,
        mut f: impl FnMut(&mut T, &Entity<W>, &E, &mut Window, &mut Context<T>) + 'static,
    ) -> Subscription {
        let (me, of, w) = (self.me.clone(), e.downgrade(), w.id());
        self.app.hear_event(e.entity_id(), move |ev, cx| {
            let Some((e, me)) = of.upgrade().zip(me.upgrade()) else { return false };
            cx.update_window(w, |w, cx| me.update(cx, |t, cx| f(t, &e, ev, w, cx))).is_some()
                || cx.windows.contains_key(&w)
        })
    }

    /// When nobody has this one any more.
    pub fn on_release(&mut self, f: impl FnOnce(&mut T, &mut App) + 'static) -> Subscription {
        let mut f = Some(f);
        self.app.hear_release(self.me.id, move |t, cx| {
            if let Some((t, f)) = t.downcast_mut().zip(f.take()) {
                f(t, cx);
            }
            false
        })
    }
    pub fn observe_release<W: 'static>(
        &mut self,
        e: &Entity<W>,
        f: impl FnOnce(&mut T, &mut W, &mut Context<T>) + 'static,
    ) -> Subscription {
        let (me, mut f) = (self.me.clone(), Some(f));
        self.app.hear_release(e.entity_id(), move |w, cx| {
            if let Some((w, f)) = w.downcast_mut().zip(f.take()) {
                let _ = me.update(cx, |t, cx| f(t, w, cx));
            }
            false
        })
    }
    pub fn observe_release_in<W: 'static>(
        &mut self,
        e: &Entity<W>,
        window: &Window,
        f: impl FnOnce(&mut T, &mut W, &mut Window, &mut Context<T>) + 'static,
    ) -> Subscription {
        let (me, window, mut f) = (self.me.clone(), window.id(), Some(f));
        self.app.hear_release(e.entity_id(), move |w, cx| {
            if let Some((w, f)) = w.downcast_mut().zip(f.take()) {
                cx.update_window(window, |window, cx| {
                    let _ = me.update(cx, |t, cx| f(t, w, window, cx));
                });
            }
            false
        })
    }

    fn on_news(
        &mut self,
        news: WindowNews,
        w: &Window,
        mut f: impl FnMut(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) -> Subscription {
        let (me, w) = (self.me.clone(), w.id());
        let call = move |cx: &mut App, id| {
            let Some(me) = me.upgrade() else { return false };
            if id == w {
                cx.update_window(w, |w, cx| me.update(cx, |t, cx| f(t, w, cx)));
            }
            true
        };
        let (l, sub) = self.app.listener::<OnWindow>(Rc::new(RefCell::new(call)));
        self.app.on_news.entry(news).or_default().push(l);
        sub
    }
    pub fn observe_window_appearance(
        &mut self,
        w: &Window,
        f: impl FnMut(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) -> Subscription {
        self.on_news(WindowNews::Appearance, w, f)
    }
    pub fn observe_window_activation(
        &mut self,
        w: &Window,
        f: impl FnMut(&mut T, &mut Window, &mut Context<T>) + 'static,
    ) -> Subscription {
        self.on_news(WindowNews::Activation, w, f)
    }

    pub fn defer_in(&mut self, w: &Window, f: impl FnOnce(&mut T, &mut Window, &mut Context<T>) + 'static) {
        let (me, w) = (self.me.clone(), w.id());
        self.app.defer(move |cx| {
            cx.update_window(w, |w, cx| {
                let _ = me.update(cx, |t, cx| f(t, w, cx));
            });
        });
    }

    pub fn spawn<R: 'static>(&self, f: impl AsyncFnOnce(WeakEntity<T>, &mut AsyncApp) -> R + 'static) -> Task<R> {
        let (me, mut cx) = (self.me.clone(), self.app.to_async());
        task::spawn(async move { f(me, &mut cx).await })
    }

    /// For what happens to an element: it does nothing if this one is gone.
    pub fn listener<E: ?Sized>(
        &self,
        f: impl Fn(&mut T, &E, &mut Window, &mut Context<T>) + 'static,
    ) -> impl Fn(&E, &mut Window, &mut App) + 'static {
        let me = self.me.clone();
        move |e, w, cx| {
            let _ = me.update(cx, |t, cx| f(t, e, w, cx));
        }
    }
    /// The same for what has to answer something.
    pub fn processor<E, R>(
        &self,
        f: impl Fn(&mut T, E, &mut Window, &mut Context<T>) -> R + 'static,
    ) -> impl Fn(E, &mut Window, &mut App) -> R + 'static {
        let me = self.entity();
        move |e, w, cx| me.update(cx, |t, cx| f(t, e, w, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct Counter(i32);
    struct More(i32);
    impl EventEmitter<More> for Counter {}

    #[test]
    fn it_tells_when_the_change_is_over() {
        let app = App::start();
        let cx = &mut *app.borrow_mut();
        let told = Rc::new(RefCell::new(Vec::new()));
        let one = cx.new(|_| Counter(1));
        let t = told.clone();
        let two = cx.new(|cx: &mut Context<Counter>| {
            cx.observe(&one, |me: &mut Counter, one, cx| me.0 = one.read(cx).0 * 10).detach();
            cx.subscribe(&one, move |me: &mut Counter, _, e: &More, _| t.borrow_mut().push((me.0, e.0))).detach();
            Counter(0)
        });
        one.update(cx, |c, cx| {
            c.0 = 5;
            cx.notify();
            cx.emit(More(7));
            cx.notify();
            assert_eq!(two.read(cx).0, 0);
        });
        assert_eq!(two.read(cx).0, 50);
        assert_eq!(*told.borrow(), [(50, 7)]);
    }

    #[test]
    fn what_was_told_before_is_not_heard() {
        let app = App::start();
        let cx = &mut *app.borrow_mut();
        let one = cx.new(|_| Counter(1));
        let heard = Rc::new(Cell::new(0));
        let h = heard.clone();
        let sub = one.update(cx, |_, cx| {
            cx.notify();
            let me = cx.entity();
            App::observe(cx, &me, move |_, _| h.set(h.get() + 1))
        });
        assert_eq!(heard.get(), 0);
        one.update(cx, |_, cx| cx.notify());
        assert_eq!(heard.get(), 1);
        drop(sub);
        one.update(cx, |_, cx| cx.notify());
        assert_eq!(heard.get(), 1);
    }

    #[test]
    fn an_entity_ends_with_its_last_handle() {
        let app = App::start();
        let cx = &mut *app.borrow_mut();
        let last = Rc::new(Cell::new(0));
        let l = last.clone();
        let one = cx.new(|cx| {
            cx.on_release(move |me: &mut Counter, _| l.set(me.0)).detach();
            Counter(3)
        });
        let weak = one.downgrade();
        one.update(cx, |c, _| c.0 = 4);
        drop(one);
        assert!(weak.upgrade().is_none());
        cx.change(|_| {});
        assert_eq!(last.get(), 4);
        assert!(cx.entities.is_empty() && cx.on_release.is_empty());
    }
}
