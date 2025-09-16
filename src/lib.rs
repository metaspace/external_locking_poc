pub mod example {
    use std::pin::Pin;

    use crate::ds::*;
    use crate::lock::{Lock, LockedBy};
    use pinned_init::{pin_data, stack_pin_init};

    #[pin_data]
    pub struct MultiDs {
        #[pin]
        ds1: DataStructure<ExternalLock>,
        #[pin]
        ds2: DataStructure<ExternalLock>,
    }

    impl MultiDs {
        fn new<U>(owner: &Lock<U>) -> Self {
            Self {
                ds1: DataStructure::new_with_owner(owner),
                ds2: DataStructure::new_with_owner(owner),
            }
        }
    }

    pub fn foo() {
        let lock = Lock::new(());
        let ds = LockedBy::new(&lock, MultiDs::new(&lock));
        let mut guard = lock.lock();

        let (multi, unlocker) = ds.access(&mut guard);
        let mut guard = multi.ds1.access(unlocker.clone());
        let mut guard2 = multi.ds2.access(unlocker);
        guard.some_ref_fn();
        guard.some_mut_fn(5);
        guard2.some_mut_fn(5);
        guard.some_mut_fn(5);
    }

    #[allow(dead_code)]
    pub fn bar() {
        stack_pin_init!(let ds = Lock::new_external((4,5)) );
        let _ds: Pin<&mut Lock<MultiDs>> = ds;
    }

    mod generated {
        use std::ptr::NonNull;

        use crate::{
            ds::DataStructure,
            lock_init::{ExternalLockInit, StageTwoInit},
        };
        use pinned_init::pin_init;

        use super::MultiDs;

        struct ExternalLockOwner<O>(NonNull<O>);
        impl<O> StageTwoInit<MultiDs, (u32, u32)> for ExternalLockOwner<O> {
            fn init(self, args: (u32, u32)) -> impl pinned_init::PinInit<MultiDs> {
                pin_init!(MultiDs {
                    ds1 <- unsafe {DataStructure::init_owner(self.0.as_ptr())}.init(args.0),
                    ds2 <- unsafe {DataStructure::init_owner(self.0.as_ptr())}.init(args.1),
                })
            }
        }

        impl<O> ExternalLockInit<O, (u32, u32)> for MultiDs {
            unsafe fn init_owner(owner: *mut O) -> impl StageTwoInit<Self, (u32, u32)> {
                ExternalLockOwner(NonNull::new_unchecked(owner))
            }
        }
    }
}

pub mod ds {
    use pinned_init::pin_data;

    // TODO: Pin the lock so it is address stable.
    use crate::lock::{DoUnlocked, Lock};
    use core::{
        ops::{Deref, DerefMut},
        ptr::NonNull,
    };
    use std::{ffi::c_void, marker::PhantomData};

    mod private {
        pub trait AccessType {}
    }

    pub trait AccessType: private::AccessType {}
    pub struct InternalLock;
    impl private::AccessType for InternalLock {}
    impl AccessType for InternalLock {}
    pub struct ExternalLock;
    impl private::AccessType for ExternalLock {}
    impl AccessType for ExternalLock {}

    // Some kind of internally synchronized (kernel C) data structure.
    #[pin_data]
    pub struct DataStructure<A: AccessType> {
        protected: u32,
        lock: crate::lock::Lock<()>,
        owner: NonNull<c_void>,
        _p: PhantomData<A>,
    }

    unsafe impl<A: AccessType> Send for DataStructure<A> {}
    unsafe impl<A: AccessType> Sync for DataStructure<A> {}

    // Access either via locking or &mut.
    impl<A: AccessType> DataStructure<A> {}

    impl DataStructure<InternalLock> {
        pub fn new() -> Self {
            Self {
                protected: 0,
                lock: crate::lock::Lock::new(()),
                owner: NonNull::dangling(),
                _p: PhantomData,
            }
        }

        pub fn lock(&self) -> DataStructureGuard<'_> {
            let ds = unsafe { NonNull::new_unchecked((self as *const Self).cast_mut()) };
            DataStructureGuard {
                access: DataStructureAccess {
                    ds,
                    unlock: GuardUnlock {
                        guard: self.lock.lock(),
                    },
                    _p: PhantomData,
                },
            }
        }
    }

    impl DataStructure<ExternalLock> {
        pub fn new_with_owner<U>(owner: &Lock<U>) -> Self {
            Self {
                protected: 0,
                lock: crate::lock::Lock::new(()),
                owner: unsafe {
                    NonNull::new_unchecked((owner as *const Lock<U>).cast_mut().cast())
                },
                _p: PhantomData,
            }
        }

        pub unsafe fn new_with_ptr_owner<U>(owner: NonNull<U>) -> Self {
            Self {
                protected: 0,
                lock: crate::lock::Lock::new(()),
                owner: owner.cast(),
                _p: PhantomData,
            }
        }

        pub fn access<L: DoUnlocked>(
            &mut self,
            unlock: L,
        ) -> DataStructureAccess<'_, L, ExternalLock> {
            assert!(self.owner == unlock.owner().cast());
            let ds = unsafe { NonNull::new_unchecked(self) };
            DataStructureAccess {
                ds,
                unlock,
                _p: PhantomData,
            }
        }
    }

    pub struct DataStructureAccess<'a, L, A: AccessType> {
        ds: NonNull<DataStructure<A>>,
        unlock: L,
        _p: PhantomData<&'a mut ()>,
    }

    impl<L, A: AccessType> DataStructureAccess<'_, L, A>
    where
        L: DoUnlocked,
    {
        pub fn some_mut_fn(&mut self, value: u32) {
            //unsafe { self.unlock.do_unlocked(|| todo!()) };
            let this = unsafe { self.ds.as_mut() };
            this.protected += value;
        }

        pub fn some_ref_fn(&self) -> &u32 {
            let this = unsafe { self.ds.as_ref() };
            &this.protected
        }
    }

    pub struct DataStructureGuard<'a> {
        access: DataStructureAccess<'a, GuardUnlock<'a>, InternalLock>,
    }

    impl<'a> Deref for DataStructureGuard<'a> {
        type Target = DataStructureAccess<'a, GuardUnlock<'a>, InternalLock>;

        fn deref(&self) -> &Self::Target {
            &self.access
        }
    }

    impl<'a> DerefMut for DataStructureGuard<'a> {
        fn deref_mut(&mut self) -> &mut Self::Target {
            &mut self.access
        }
    }

    pub struct GuardUnlock<'a> {
        guard: crate::lock::LockGuard<'a, ()>,
    }

    impl<'a> DoUnlocked for GuardUnlock<'a> {
        unsafe fn do_unlocked<U>(&mut self, cb: impl FnOnce() -> U) -> U {
            self.guard.do_unlocked(cb)
        }

        fn owner(&self) -> NonNull<c_void> {
            self.guard.owner()
        }
    }

    mod external_lock_init {
        use std::{marker::PhantomData, ptr::NonNull};

        use pinned_init::{pin_init, PinInit};

        use crate::lock::Lock;
        use crate::lock_init::{ExternalLockInit, StageTwoInit};

        use super::{DataStructure, ExternalLock};

        struct StageTwoInitDs<O>(NonNull<O>);
        impl<O> StageTwoInit<DataStructure<ExternalLock>, u32> for StageTwoInitDs<O> {
            fn init(self, args: u32) -> impl PinInit<DataStructure<ExternalLock>> {
                pin_init!(DataStructure {
                    protected: args,
                    lock: Lock::new(()),
                    owner: self.0.cast(),
                    _p: PhantomData,
                })
            }
        }

        impl<O> ExternalLockInit<O, u32> for DataStructure<ExternalLock> {
            unsafe fn init_owner(owner: *mut O) -> impl StageTwoInit<Self, u32> {
                StageTwoInitDs(unsafe { NonNull::new_unchecked(owner) })
            }
        }
    }
}

pub mod ds1 {
    use std::{marker::PhantomData, ptr::NonNull};

    pub struct DataStructure {
        protected: u32,
        lock: crate::lock::Lock<()>,
    }

    impl DataStructure {
        pub fn new() -> Self {
            Self {
                protected: 0,
                lock: crate::lock::Lock::new(()),
            }
        }

        pub fn lock(&self) -> DataStructureGuard<'_> {
            let ds = unsafe { NonNull::new_unchecked((self as *const Self).cast_mut()) };
            DataStructureGuard {
                ds,
                guard: self.lock.lock(),
                _p: PhantomData,
            }
        }
    }

    pub struct DataStructureGuard<'a> {
        ds: NonNull<DataStructure>,
        guard: crate::lock::LockGuard<'a, ()>,
        _p: PhantomData<&'a mut ()>,
    }

    impl DataStructureGuard<'_> {
        pub fn some_mut_fn(&mut self, value: u32) {
            let this = unsafe { self.ds.as_mut() };
            self.guard.do_unlocked(|| todo!());
            this.protected = value;
        }
    }

    pub mod use_it {
        use super::DataStructure;
        use crate::lock::Lock;

        struct MultiDs {
            ds1: DataStructure,
            ds2: DataStructure,
            value: u32,
        }

        impl MultiDs {
            fn new() -> Self {
                Self {
                    ds1: DataStructure::new(),
                    ds2: DataStructure::new(),
                    value: 0,
                }
            }
        }

        pub fn foo() {
            let ds = Lock::new(MultiDs::new());
            let mut guard = ds.lock();
            guard.value = 5;
            guard.ds1.lock().some_mut_fn(5); // <- Might allocate
            let mut g2 = guard.ds2.lock(); // <- So many locking operations
            g2.some_mut_fn(4); // <- Might allocate
        }
    }
}

pub mod ds2 {
    use core::{
        ops::{Deref, DerefMut},
        ptr::NonNull,
    };
    use std::marker::PhantomData;

    // Some kind of internally synchronized (kernel C) data structure.
    pub struct DataStructure {
        protected: u32,
        lock: crate::lock::Lock<()>,
    }

    // Access either via locking or &mut.
    impl DataStructure {
        pub fn new() -> Self {
            Self {
                protected: 0,
                lock: crate::lock::Lock::new(()),
            }
        }

        pub fn lock(&self) -> DataStructureGuard<'_> {
            let ds = unsafe { NonNull::new_unchecked((self as *const Self).cast_mut()) };
            DataStructureGuard {
                _guard: self.lock.lock(),
                access: DataStructureAccess {
                    ds,
                    _p: PhantomData,
                },
            }
        }

        pub fn access(&mut self) -> DataStructureAccess<'_> {
            let ds = unsafe { NonNull::new_unchecked(self) };
            DataStructureAccess {
                ds,
                _p: PhantomData,
            }
        }
    }

    pub struct DataStructureAccess<'a> {
        ds: NonNull<DataStructure>,
        _p: PhantomData<&'a mut ()>,
    }

    impl DataStructureAccess<'_> {
        pub fn some_mut_fn(&mut self, value: u32) {
            //unsafe { self.unlock.do_unlocked(|| todo!()) };
            let this = unsafe { self.ds.as_mut() };
            this.protected = value;
        }

        pub fn some_ref_fn(&self) -> &u32 {
            let this = unsafe { self.ds.as_ref() };
            &this.protected
        }
    }

    pub struct DataStructureGuard<'a> {
        _guard: crate::lock::LockGuard<'a, ()>,
        access: DataStructureAccess<'a>,
    }

    impl<'a> Deref for DataStructureGuard<'a> {
        type Target = DataStructureAccess<'a>;

        fn deref(&self) -> &Self::Target {
            &self.access
        }
    }

    impl<'a> DerefMut for DataStructureGuard<'a> {
        fn deref_mut(&mut self) -> &mut Self::Target {
            &mut self.access
        }
    }
    pub mod use_it {
        use super::DataStructure;
        use crate::lock::Lock;

        struct MultiDs {
            ds1: DataStructure,
            #[allow(dead_code)]
            ds2: DataStructure,
            value: u32,
        }

        impl MultiDs {
            fn new() -> Self {
                Self {
                    ds1: DataStructure::new(),
                    ds2: DataStructure::new(),
                    value: 0,
                }
            }
        }

        pub fn foo() {
            let ds = Lock::new(MultiDs::new());
            let mut guard = ds.lock();
            guard.value = 5;
            guard.ds1.access().some_mut_fn(5); // <- Might allocate
        }
    }
}

pub mod lock_init {
    use pinned_init::PinInit;

    pub trait StageTwoInit<T: ?Sized, A: ?Sized> {
        fn init(self, args: A) -> impl PinInit<T>;
    }

    pub trait ExternalLockInit<O, A: ?Sized> {
        unsafe fn init_owner(owner: *mut O) -> impl StageTwoInit<Self, A>;
    }
}

pub mod lock {
    use core::ops::{Deref, DerefMut};
    use std::{
        cell::UnsafeCell,
        ffi::c_void,
        marker::PhantomData,
        ptr::{self, NonNull},
        sync::atomic::{AtomicBool, Ordering},
    };

    use pinned_init::{pin_init_from_closure, PinInit};

    use crate::{
        guard::ScopeGuard,
        lock_init::{ExternalLockInit, StageTwoInit},
    };

    pub struct Lock<T> {
        state: AtomicBool,
        protected: UnsafeCell<T>,
    }

    unsafe impl<T> Send for Lock<T> {}
    unsafe impl<T> Sync for Lock<T> {}

    pub struct LockGuard<'a, T> {
        lock: NonNull<Lock<T>>,
        _p: core::marker::PhantomData<&'a T>,
    }

    impl<'a, T> LockGuard<'a, T> {
        pub fn do_unlocked<U>(&mut self, cb: impl FnOnce() -> U) -> U {
            unsafe { Lock::unlock(self.lock) };
            let _relock = ScopeGuard::new(|| unsafe { Lock::relock(self.lock) });
            cb()
        }

        fn unlocker<'b>(&mut self) -> Unlocker<'b, T> {
            Unlocker {
                lock: self.lock,
                _p: PhantomData,
            }
        }

        pub fn owner(&self) -> NonNull<c_void> {
            self.lock.cast()
        }
    }

    impl<'a, T> Deref for LockGuard<'a, T> {
        type Target = T;

        fn deref(&self) -> &Self::Target {
            unsafe { &*self.lock.as_ref().protected.get() }
        }
    }

    impl<'a, T> DerefMut for LockGuard<'a, T> {
        fn deref_mut(&mut self) -> &mut Self::Target {
            unsafe { self.lock.as_mut().protected.get_mut() }
        }
    }

    impl<T> Drop for LockGuard<'_, T> {
        fn drop(&mut self) {
            unsafe { self.lock.as_mut() }
                .state
                .store(false, Ordering::Release);
        }
    }

    pub struct Unlocker<'a, T> {
        lock: NonNull<Lock<T>>,
        _p: PhantomData<&'a ()>,
    }

    impl<'a, T> Clone for Unlocker<'a, T> {
        fn clone(&self) -> Self {
            Self {
                lock: self.lock.clone(),
                _p: PhantomData,
            }
        }
    }

    impl<'a, T> DoUnlocked for Unlocker<'a, T> {
        unsafe fn do_unlocked<U>(&mut self, cb: impl FnOnce() -> U) -> U {
            unsafe { Lock::unlock(self.lock) };
            let _relock = ScopeGuard::new(|| unsafe { Lock::relock(self.lock) });
            cb()
        }

        fn owner(&self) -> NonNull<c_void> {
            unsafe { NonNull::new_unchecked(self.lock.as_ptr().cast()) }
        }
    }

    pub trait DoUnlocked {
        unsafe fn do_unlocked<U>(&mut self, cb: impl FnOnce() -> U) -> U;
        fn owner(&self) -> NonNull<c_void>;
    }

    impl<T> Lock<T> {
        pub fn new(value: T) -> Self {
            Self {
                state: AtomicBool::new(false),
                protected: UnsafeCell::new(value),
            }
        }

        pub fn lock(&self) -> LockGuard<'_, T> {
            loop {
                if let Ok(_) =
                    self.state
                        .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
                {
                    break;
                }
            }

            LockGuard {
                lock: unsafe { NonNull::new_unchecked((self as *const Self).cast_mut()) },
                _p: PhantomData,
            }
        }

        pub unsafe fn unlock(this: NonNull<Self>) {
            loop {
                if let Ok(_) = unsafe { this.as_ref() }.state.compare_exchange(
                    false,
                    true,
                    Ordering::Acquire,
                    Ordering::Relaxed,
                ) {
                    break;
                }
            }
        }

        pub unsafe fn relock(mut this: NonNull<Self>) {
            unsafe { this.as_mut() }
                .state
                .store(false, Ordering::Release);
        }

        pub fn new_external<A>(args: A) -> impl PinInit<Self>
        where
            T: ExternalLockInit<Self, A>,
        {
            unsafe {
                pin_init_from_closure(|slot: *mut Self| {
                    ptr::write(&raw mut (*slot).state, AtomicBool::new(false));
                    T::init_owner(slot)
                        .init(args)
                        .__pinned_init(UnsafeCell::raw_get(&raw const (*slot).protected))
                })
            }
        }
    }

    pub struct LockedBy<T, U> {
        owner: NonNull<Lock<U>>,
        data: UnsafeCell<T>,
    }

    unsafe impl<T, U> Send for LockedBy<T, U> {}
    unsafe impl<T, U> Sync for LockedBy<T, U> {}

    impl<T, U> LockedBy<T, U> {
        pub fn new(owner: &Lock<U>, data: T) -> Self {
            // TODO: Assert size of lock > 0
            Self {
                owner: unsafe { NonNull::new_unchecked((owner as *const Lock<U>).cast_mut()) },
                data: UnsafeCell::new(data),
            }
        }

        pub fn access_with_unlock<S>(
            &self,
            guard: &mut LockGuard<U>,
            closure: impl FnOnce(&mut T, Unlocker<'_, U>) -> S,
        ) -> S {
            assert!(self.owner == guard.lock);
            // TODO: Assert size of lock > 0
            let unlock = guard.unlocker();
            closure(unsafe { &mut *self.data.get() }, unlock)
        }

        pub fn access<'a>(&self, guard: &'a mut LockGuard<U>) -> (&'a mut T, Unlocker<'a, U>) {
            assert!(self.owner == guard.lock);
            // TODO: Assert size of lock > 0
            let unlocker = guard.unlocker();
            (unsafe { &mut *self.data.get() }, unlocker)
        }
    }
}

pub mod guard {
    use core::ops::{Deref, DerefMut};

    pub struct ScopeGuard<T, F: FnOnce(T)>(Option<(T, F)>);

    impl<T, F: FnOnce(T)> ScopeGuard<T, F> {
        /// Creates a new guarded object wrapping the given data and with the given cleanup function.
        pub fn new_with_data(data: T, cleanup_func: F) -> Self {
            // INVARIANT: The struct is being initialised with `Some(_)`.
            Self(Some((data, cleanup_func)))
        }

        /// Prevents the cleanup function from running and returns the guarded data.
        pub fn dismiss(mut self) -> T {
            // INVARIANT: This is the exception case in the invariant; it is not visible to callers
            // because this function consumes `self`.
            self.0.take().unwrap().0
        }
    }

    impl ScopeGuard<(), fn(())> {
        /// Creates a new guarded object with the given cleanup function.
        pub fn new(cleanup: impl FnOnce()) -> ScopeGuard<(), impl FnOnce(())> {
            ScopeGuard::new_with_data((), move |()| cleanup())
        }
    }

    impl<T, F: FnOnce(T)> Deref for ScopeGuard<T, F> {
        type Target = T;

        fn deref(&self) -> &T {
            // The type invariants guarantee that `unwrap` will succeed.
            &self.0.as_ref().unwrap().0
        }
    }

    impl<T, F: FnOnce(T)> DerefMut for ScopeGuard<T, F> {
        fn deref_mut(&mut self) -> &mut T {
            // The type invariants guarantee that `unwrap` will succeed.
            &mut self.0.as_mut().unwrap().0
        }
    }

    impl<T, F: FnOnce(T)> Drop for ScopeGuard<T, F> {
        fn drop(&mut self) {
            // Run the cleanup function if one is still present.
            if let Some((data, cleanup)) = self.0.take() {
                cleanup(data)
            }
        }
    }
}
