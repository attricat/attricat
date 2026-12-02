//! Compiled component cache, invocation gates and resource limits, linkers and the epoch ticker.

use super::*;

impl ComponentCache {
    pub(super) fn get(&mut self, key: &ComponentCacheKey) -> Option<Arc<Component>> {
        let component = self.components.get(key)?.clone();
        self.lru.retain(|cached| cached != key);
        self.lru.push_back(key.clone());
        Some(component)
    }

    /// Keeps `component`, evicting the least recently used beyond the limits.
    /// The flag tells whether anything was evicted.
    pub(super) fn insert(
        &mut self,
        key: ComponentCacheKey,
        component: Arc<Component>,
    ) -> (Arc<Component>, bool) {
        if let Some(component) = self.get(&key) {
            return (component, false);
        }
        self.components.insert(key.clone(), component.clone());
        self.lru.push_back(key);
        let mut evicted = false;
        while (self.components.len() > MAX_CACHED_COMPONENTS
            || self.compiled_bytes() > MAX_CACHED_COMPONENT_BYTES)
            && self.components.len() > 1
            && let Some(oldest) = self.lru.pop_front()
        {
            self.components.remove(&oldest);
            evicted = true;
        }
        (component, evicted)
    }

    /// Whether `key` failed to compile recently enough not to try again.
    pub(super) fn failed_recently(&mut self, key: &ComponentCacheKey) -> bool {
        self.failed
            .retain(|_, failed_at| failed_at.elapsed() < FAILED_COMPILATION_RETRY);
        self.failed.contains_key(key)
    }

    pub(super) fn compiled_bytes(&self) -> usize {
        self.components
            .values()
            .map(|component| {
                let image = component.image_range();
                image.end as usize - image.start as usize
            })
            .sum()
    }
}

impl InvocationGate {
    pub(super) fn new() -> Self {
        Self {
            process: Arc::new(Semaphore::new(MAX_CONCURRENT_INVOCATIONS)),
            workspaces: Arc::default(),
        }
    }

    /// Waits for room. The workspace comes first, so a workspace at its share
    /// waits without holding a place others could use.
    pub(super) async fn enter(
        &self,
        workspace_id: Uuid,
    ) -> Result<InvocationPermit, ExtensionRuntimeError> {
        let workspace = self
            .workspaces
            .lock()
            .expect("invocation gate is not poisoned")
            .entry(workspace_id)
            .or_insert_with(|| Arc::new(Semaphore::new(MAX_CONCURRENT_WORKSPACE_INVOCATIONS)))
            .clone();
        let closed = |_| ExtensionRuntimeError::Runtime("invocation gate closed".into());
        Ok(InvocationPermit {
            _workspace: workspace.acquire_owned().await.map_err(closed)?,
            _process: self.process.clone().acquire_owned().await.map_err(closed)?,
        })
    }
}

impl InvocationLimits {
    pub(super) fn new(max_memory_bytes: usize, max_table_elements: usize) -> Self {
        Self {
            memory_bytes_left: max_memory_bytes,
            table_elements_left: max_table_elements,
            memory_bytes_granted: 0,
            memory_refused: false,
        }
    }
}

impl wasmtime::ResourceLimiter for InvocationLimits {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let added = desired.saturating_sub(current);
        if added > self.memory_bytes_left {
            self.memory_refused = true;
            return Ok(false);
        }
        self.memory_bytes_left -= added;
        self.memory_bytes_granted += added;
        Ok(true)
    }

    fn table_growing(
        &mut self,
        current: usize,
        desired: usize,
        _maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let added = desired.saturating_sub(current);
        if added > self.table_elements_left {
            return Ok(false);
        }
        self.table_elements_left -= added;
        Ok(true)
    }

    fn instances(&self) -> usize {
        MAX_INSTANCES
    }

    fn tables(&self) -> usize {
        MAX_TABLES
    }

    fn memories(&self) -> usize {
        MAX_MEMORIES
    }
}

impl Linkers {
    pub(super) fn new(engine: &Engine) -> Result<Self, ExtensionRuntimeError> {
        Ok(Self {
            unified: unified::linker(engine)?,
        })
    }
}

impl ExtensionEpochTicker {
    pub(super) fn start(engine: Arc<Engine>) -> Result<Self, ExtensionRuntimeError> {
        let (shutdown, stopped) = std::sync::mpsc::channel::<()>();
        std::thread::Builder::new()
            .name("extension-epoch".to_owned())
            .spawn(move || {
                while let Err(std::sync::mpsc::RecvTimeoutError::Timeout) =
                    stopped.recv_timeout(EPOCH_TICK_INTERVAL)
                {
                    engine.increment_epoch();
                }
            })
            .map_err(runtime_error)?;
        Ok(Self {
            _shutdown: shutdown,
        })
    }
}
