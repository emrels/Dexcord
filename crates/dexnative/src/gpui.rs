//! GPUI FFI bindings for native UI injection.

use crate::signatures::SignatureDatabase;
use dexcore::{DexError, DexResult};
use std::collections::HashMap;
use std::sync::Arc;
use tracing::{info, warn};

/// Recovered GPUI function pointers and type layouts.
#[derive(Debug, Clone)]
pub struct GpuiBindings {
    /// Function pointers recovered from Discord binary
    functions: HashMap<String, usize>,

    /// Type layout information
    layouts: HashMap<String, TypeLayout>,

    /// Whether bindings are valid
    valid: bool,
}

/// Type layout information for GPUI types.
#[derive(Debug, Clone)]
pub struct TypeLayout {
    pub size: usize,
    pub alignment: usize,
    pub fields: HashMap<String, FieldLayout>,
}

/// Field layout within a type.
#[derive(Debug, Clone)]
pub struct FieldLayout {
    pub offset: usize,
    pub size: usize,
    pub type_name: String,
}

impl GpuiBindings {
    /// Resolve GPUI bindings from signature database.
    pub fn resolve(signatures: &SignatureDatabase) -> DexResult<Self> {
        info!("Resolving GPUI bindings...");

        let mut functions = HashMap::new();
        let mut layouts = HashMap::new();

        // Recover function pointers
        for (name, addr) in &signatures.gpui_functions {
            functions.insert(name.clone(), *addr);
        }

        // Recover type layouts (placeholder)
        layouts.insert(
            "Div".to_string(),
            TypeLayout {
                size: 0x88, // From Rekindle analysis
                alignment: 8,
                fields: HashMap::new(),
            },
        );

        layouts.insert(
            "SharedString".to_string(),
            TypeLayout {
                size: 16, // Arc<str> = pointer + length
                alignment: 8,
                fields: HashMap::new(),
            },
        );

        let valid = !functions.is_empty();

        if !valid {
            warn!("No GPUI functions resolved - native UI injection unavailable");
        }

        Ok(Self {
            functions,
            layouts,
            valid,
        })
    }

    /// Check if bindings are valid.
    pub fn is_valid(&self) -> bool {
        self.valid
    }

    /// Get a function pointer.
    pub fn function(&self, name: &str) -> Option<usize> {
        self.functions.get(name).copied()
    }

    /// Get a type layout.
    pub fn layout(&self, name: &str) -> Option<&TypeLayout> {
        self.layouts.get(name)
    }

    /// Create a SharedString from a Rust string.
    /// Calls the recovered `str_into_shared_string` function.
    pub fn create_shared_string(&self, s: &str) -> DexResult<*mut u8> {
        let fn_ptr = self
            .function("str_into_shared_string")
            .ok_or_else(|| DexError::GpuiFfi {
                message: "str_into_shared_string not found".to_string(),
            })?;

        // SAFETY: This calls into Discord's GPUI code via recovered function pointer.
        // The function signature is assumed to be: fn(*const u8, usize) -> *mut u8
        // where the input is a UTF-8 string pointer and length.
        let result = unsafe {
            let func: unsafe extern "C" fn(*const u8, usize) -> *mut u8 =
                std::mem::transmute(fn_ptr);
            func(s.as_ptr(), s.len())
        };

        if result.is_null() {
            return Err(DexError::GpuiFfi {
                message: "str_into_shared_string returned null".to_string(),
            });
        }

        Ok(result)
    }

    /// Create a Div element.
    /// Calls the recovered `div_new` function.
    pub fn create_div(&self) -> DexResult<*mut u8> {
        let fn_ptr = self.function("div_new").ok_or_else(|| DexError::GpuiFfi {
            message: "div_new not found".to_string(),
        })?;

        // SAFETY: Calls Discord's div_new function. Returns a new Div*.
        let result = unsafe {
            let func: unsafe extern "C" fn() -> *mut u8 = std::mem::transmute(fn_ptr);
            func()
        };

        if result.is_null() {
            return Err(DexError::GpuiFfi {
                message: "div_new returned null".to_string(),
            });
        }

        Ok(result)
    }

    /// Convert a Div to AnyElement.
    /// Calls the recovered `div_into_any_element` function.
    ///
    /// # Safety
    /// `div` must be a valid `Div*` returned by `div_new` or similar GPUI functions.
    pub unsafe fn div_into_any_element(&self, div: *mut u8) -> DexResult<*mut u8> {
        let fn_ptr = self
            .function("div_into_any_element")
            .ok_or_else(|| DexError::GpuiFfi {
                message: "div_into_any_element not found".to_string(),
            })?;

        // SAFETY: Calls Discord's div_into_any_element function.
        // `div` is a valid Div* returned by `div_new` or similar GPUI functions.
        // The function is recovered from Discord binary via signature scan.
        let func: unsafe extern "C" fn(*mut u8) -> *mut u8 = unsafe { std::mem::transmute(fn_ptr) };
        let result = func(div);

        if result.is_null() {
            return Err(DexError::GpuiFfi {
                message: "div_into_any_element returned null".to_string(),
            });
        }

        Ok(result)
    }

    /// Create an Interactivity element.
    pub fn create_interactivity(&self) -> DexResult<*mut u8> {
        let fn_ptr = self
            .function("interactivity_new")
            .ok_or_else(|| DexError::GpuiFfi {
                message: "interactivity_new not found".to_string(),
            })?;

        let result = unsafe {
            let func: unsafe extern "C" fn() -> *mut u8 = std::mem::transmute(fn_ptr);
            func()
        };

        if result.is_null() {
            return Err(DexError::GpuiFfi {
                message: "interactivity_new returned null".to_string(),
            });
        }

        Ok(result)
    }
}

/// Builder for constructing GPUI elements safely.
pub struct ElementBuilder {
    bindings: Arc<GpuiBindings>,
    root: Option<*mut u8>,
}

impl ElementBuilder {
    pub fn new(bindings: Arc<GpuiBindings>) -> Self {
        Self {
            bindings,
            root: None,
        }
    }

    /// Create a new Div as root.
    pub fn div(mut self) -> DexResult<Self> {
        let div = self.bindings.create_div()?;
        self.root = Some(div);
        Ok(self)
    }

    /// Set text content on the current element.
    pub fn text(self, text: &str) -> DexResult<Self> {
        let shared_str = self.bindings.create_shared_string(text)?;
        // TODO: Set text on div via GPUI API
        let _ = shared_str; // Suppress unused warning
        Ok(self)
    }

    /// Build and convert to AnyElement for injection.
    ///
    /// # Safety
    /// The caller must ensure the `Div*` passed to `div_into_any_element` is valid.
    pub unsafe fn build(self) -> DexResult<*mut u8> {
        let div = self.root.ok_or_else(|| DexError::GpuiFfi {
            message: "No root element".to_string(),
        })?;
        self.bindings.div_into_any_element(div)
    }
}
