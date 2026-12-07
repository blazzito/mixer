//! Agregación COM: el motor de audio crea los efectos metiéndolos dentro de
//! un objeto suyo (el "exterior"). `windows-rs` no la trae hecha, así que
//! aquí van las tablas de funciones a mano:
//!
//! - un IUnknown "no delegante" propio: lo que guarda el exterior; da las
//!   interfaces del efecto y lleva la vida del contenedor;
//! - una tabla por interfaz (APO, RT, configuración, efectos del sistema):
//!   QueryInterface/AddRef/Release van al exterior (regla de COM) y el resto
//!   se reenvía al efecto de verdad ([`crate::VozApo`]), que hace el trabajo.
//!
//! Solo aritmética de punteros y reenvío: nada aquí puede entrar en pánico.

use std::ffi::c_void;
use std::mem::offset_of;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::Win32::Foundation::{E_NOINTERFACE, E_POINTER, HANDLE};
use windows::Win32::Media::Audio::Apo::{
    APO_CONNECTION_DESCRIPTOR, APO_CONNECTION_PROPERTY, APO_REG_PROPERTIES, IAudioProcessingObject,
    IAudioProcessingObject_Vtbl, IAudioProcessingObjectConfiguration,
    IAudioProcessingObjectConfiguration_Vtbl, IAudioProcessingObjectRT,
    IAudioProcessingObjectRT_Vtbl, IAudioSystemEffects, IAudioSystemEffects_Vtbl,
    IAudioSystemEffects2, IAudioSystemEffects2_Vtbl,
};
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface};

/// Un puntero de interfaz: apunta a esto, que apunta a la tabla.
#[repr(C)]
struct Slot<V: 'static> {
    vtbl: &'static V,
}

/// El contenedor. Cada `Slot` es un puntero de interfaz distinto; de él se
/// vuelve al contenedor restando su posición (`offset_of!`).
#[repr(C)]
pub struct Agg {
    unknown: Slot<IUnknown_Vtbl>,
    apo: Slot<IAudioProcessingObject_Vtbl>,
    rt: Slot<IAudioProcessingObjectRT_Vtbl>,
    config: Slot<IAudioProcessingObjectConfiguration_Vtbl>,
    effects: Slot<IAudioSystemEffects2_Vtbl>,
    /// IUnknown del exterior. Sin referencia propia: el exterior nos
    /// contiene y vive más que nosotros (regla de la agregación).
    outer: *mut c_void,
    refs: AtomicU32,
    inner_apo: IAudioProcessingObject,
    inner_rt: IAudioProcessingObjectRT,
    inner_config: IAudioProcessingObjectConfiguration,
    inner_effects: IAudioSystemEffects2,
}

const OFF_APO: usize = offset_of!(Agg, apo);
const OFF_RT: usize = offset_of!(Agg, rt);
const OFF_CONFIG: usize = offset_of!(Agg, config);
const OFF_EFFECTS: usize = offset_of!(Agg, effects);

/// Crea el contenedor y devuelve su IUnknown no delegante (con una referencia).
///
/// # Safety
/// `outer` es el IUnknown válido del exterior, que vivirá más que el contenedor.
pub unsafe fn create(
    outer: *mut c_void,
    apo: IAudioProcessingObject,
) -> windows::core::Result<*mut c_void> {
    let agg = Box::new(Agg {
        unknown: Slot { vtbl: &ND_VTBL },
        apo: Slot { vtbl: &APO_VTBL },
        rt: Slot { vtbl: &RT_VTBL },
        config: Slot { vtbl: &CONFIG_VTBL },
        effects: Slot {
            vtbl: &EFFECTS_VTBL,
        },
        outer,
        refs: AtomicU32::new(1),
        inner_rt: apo.cast()?,
        inner_config: apo.cast()?,
        inner_effects: apo.cast()?,
        inner_apo: apo,
    });
    Ok(Box::into_raw(agg).cast())
}

/// El contenedor a partir de un puntero de interfaz suyo.
///
/// # Safety
/// `this` apunta al `Slot` que está en la posición `offset` de un `Agg` vivo.
unsafe fn agg<'a>(this: *mut c_void, offset: usize) -> &'a Agg {
    // SAFETY: lo garantiza quien llama (solo se usa desde nuestras tablas).
    unsafe { &*this.cast::<u8>().sub(offset).cast::<Agg>() }
}

/// La tabla IUnknown del exterior.
///
/// # Safety
/// `outer` es un IUnknown vivo.
unsafe fn outer_vtbl<'a>(outer: *mut c_void) -> &'a IUnknown_Vtbl {
    // SAFETY: un puntero COM apunta a un puntero a su tabla.
    unsafe { &**outer.cast::<*const IUnknown_Vtbl>() }
}

// --- IUnknown no delegante ---------------------------------------------------------

unsafe extern "system" fn nd_query(
    this: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if iid.is_null() || out.is_null() {
        return E_POINTER;
    }
    // SAFETY: `this` es el IUnknown no delegante (posición 0); punteros no nulos.
    unsafe {
        let agg = agg(this, 0);
        let base = this.cast::<u8>();
        let iid = *iid;
        let found = if iid == IUnknown::IID {
            Some(0)
        } else if iid == IAudioProcessingObject::IID {
            Some(OFF_APO)
        } else if iid == IAudioProcessingObjectRT::IID {
            Some(OFF_RT)
        } else if iid == IAudioProcessingObjectConfiguration::IID {
            Some(OFF_CONFIG)
        } else if iid == IAudioSystemEffects::IID || iid == IAudioSystemEffects2::IID {
            Some(OFF_EFFECTS)
        } else {
            None
        };
        let Some(offset) = found else {
            *out = std::ptr::null_mut();
            return E_NOINTERFACE;
        };
        let pointer = base.add(offset).cast::<c_void>();
        *out = pointer;
        if offset == 0 {
            agg.refs.fetch_add(1, Ordering::Relaxed);
        } else {
            // Las interfaces delegan: su referencia es del exterior.
            (outer_vtbl(agg.outer).AddRef)(agg.outer);
        }
        HRESULT(0)
    }
}

unsafe extern "system" fn nd_add_ref(this: *mut c_void) -> u32 {
    // SAFETY: `this` es el IUnknown no delegante de un `Agg` vivo.
    unsafe { agg(this, 0) }.refs.fetch_add(1, Ordering::Relaxed) + 1
}

unsafe extern "system" fn nd_release(this: *mut c_void) -> u32 {
    // SAFETY: `this` es el IUnknown no delegante de un `Agg` vivo.
    let left = unsafe { agg(this, 0) }.refs.fetch_sub(1, Ordering::AcqRel) - 1;
    if left == 0 {
        // SAFETY: era la última referencia: el `Box` de `create` se libera
        // una sola vez (suelta también las interfaces del efecto).
        drop(unsafe { Box::from_raw(this.cast::<Agg>()) });
    }
    left
}

static ND_VTBL: IUnknown_Vtbl = IUnknown_Vtbl {
    QueryInterface: nd_query,
    AddRef: nd_add_ref,
    Release: nd_release,
};

// --- IUnknown delegante (para cada interfaz) --------------------------------

unsafe extern "system" fn d_query<const OFF: usize>(
    this: *mut c_void,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    // SAFETY: `this` es el `Slot` en `OFF` de un `Agg` vivo; el exterior vive.
    unsafe {
        let outer = agg(this, OFF).outer;
        (outer_vtbl(outer).QueryInterface)(outer, iid, out)
    }
}

unsafe extern "system" fn d_add_ref<const OFF: usize>(this: *mut c_void) -> u32 {
    // SAFETY: como en `d_query`.
    unsafe {
        let outer = agg(this, OFF).outer;
        (outer_vtbl(outer).AddRef)(outer)
    }
}

unsafe extern "system" fn d_release<const OFF: usize>(this: *mut c_void) -> u32 {
    // SAFETY: como en `d_query`.
    unsafe {
        let outer = agg(this, OFF).outer;
        (outer_vtbl(outer).Release)(outer)
    }
}

const fn delegating<const OFF: usize>() -> IUnknown_Vtbl {
    IUnknown_Vtbl {
        QueryInterface: d_query::<OFF>,
        AddRef: d_add_ref::<OFF>,
        Release: d_release::<OFF>,
    }
}

// --- Reenvío al efecto ----------------------------------------------------------------

/// Llama al método `$m` de la interfaz interior `$field` con `$args`.
macro_rules! forward {
    ($this:ident, $off:ident, $field:ident, $m:ident $(, $arg:expr)*) => {{
        // SAFETY: `$this` es el `Slot` en `$off` de un `Agg` vivo; la
        // interfaz interior vive tanto como él.
        unsafe {
            let inner = &agg($this, $off).$field;
            (inner.vtable().$m)(inner.as_raw() $(, $arg)*)
        }
    }};
}

unsafe extern "system" fn apo_reset(this: *mut c_void) -> HRESULT {
    forward!(this, OFF_APO, inner_apo, Reset)
}
unsafe extern "system" fn apo_latency(this: *mut c_void, out: *mut i64) -> HRESULT {
    forward!(this, OFF_APO, inner_apo, GetLatency, out)
}
unsafe extern "system" fn apo_registration(
    this: *mut c_void,
    out: *mut *mut APO_REG_PROPERTIES,
) -> HRESULT {
    forward!(this, OFF_APO, inner_apo, GetRegistrationProperties, out)
}
unsafe extern "system" fn apo_initialize(this: *mut c_void, size: u32, data: *const u8) -> HRESULT {
    forward!(this, OFF_APO, inner_apo, Initialize, size, data)
}
unsafe extern "system" fn apo_input_format(
    this: *mut c_void,
    opposite: *mut c_void,
    requested: *mut c_void,
    out: *mut *mut c_void,
) -> HRESULT {
    forward!(
        this,
        OFF_APO,
        inner_apo,
        IsInputFormatSupported,
        opposite,
        requested,
        out
    )
}
unsafe extern "system" fn apo_output_format(
    this: *mut c_void,
    opposite: *mut c_void,
    requested: *mut c_void,
    out: *mut *mut c_void,
) -> HRESULT {
    forward!(
        this,
        OFF_APO,
        inner_apo,
        IsOutputFormatSupported,
        opposite,
        requested,
        out
    )
}
unsafe extern "system" fn apo_channels(this: *mut c_void, out: *mut u32) -> HRESULT {
    forward!(this, OFF_APO, inner_apo, GetInputChannelCount, out)
}

static APO_VTBL: IAudioProcessingObject_Vtbl = IAudioProcessingObject_Vtbl {
    base__: delegating::<OFF_APO>(),
    Reset: apo_reset,
    GetLatency: apo_latency,
    GetRegistrationProperties: apo_registration,
    Initialize: apo_initialize,
    IsInputFormatSupported: apo_input_format,
    IsOutputFormatSupported: apo_output_format,
    GetInputChannelCount: apo_channels,
};

unsafe extern "system" fn rt_process(
    this: *mut c_void,
    inputs: u32,
    input: *const *const APO_CONNECTION_PROPERTY,
    outputs: u32,
    output: *mut *mut APO_CONNECTION_PROPERTY,
) {
    forward!(
        this, OFF_RT, inner_rt, APOProcess, inputs, input, outputs, output
    )
}
unsafe extern "system" fn rt_input_frames(this: *mut c_void, frames: u32) -> u32 {
    forward!(this, OFF_RT, inner_rt, CalcInputFrames, frames)
}
unsafe extern "system" fn rt_output_frames(this: *mut c_void, frames: u32) -> u32 {
    forward!(this, OFF_RT, inner_rt, CalcOutputFrames, frames)
}

static RT_VTBL: IAudioProcessingObjectRT_Vtbl = IAudioProcessingObjectRT_Vtbl {
    base__: delegating::<OFF_RT>(),
    APOProcess: rt_process,
    CalcInputFrames: rt_input_frames,
    CalcOutputFrames: rt_output_frames,
};

unsafe extern "system" fn config_lock(
    this: *mut c_void,
    inputs: u32,
    input: *const *const APO_CONNECTION_DESCRIPTOR,
    outputs: u32,
    output: *const *const APO_CONNECTION_DESCRIPTOR,
) -> HRESULT {
    forward!(
        this,
        OFF_CONFIG,
        inner_config,
        LockForProcess,
        inputs,
        input,
        outputs,
        output
    )
}
unsafe extern "system" fn config_unlock(this: *mut c_void) -> HRESULT {
    forward!(this, OFF_CONFIG, inner_config, UnlockForProcess)
}

static CONFIG_VTBL: IAudioProcessingObjectConfiguration_Vtbl =
    IAudioProcessingObjectConfiguration_Vtbl {
        base__: delegating::<OFF_CONFIG>(),
        LockForProcess: config_lock,
        UnlockForProcess: config_unlock,
    };

unsafe extern "system" fn effects_list(
    this: *mut c_void,
    ids: *mut *mut GUID,
    count: *mut u32,
    event: HANDLE,
) -> HRESULT {
    forward!(
        this,
        OFF_EFFECTS,
        inner_effects,
        GetEffectsList,
        ids,
        count,
        event
    )
}

static EFFECTS_VTBL: IAudioSystemEffects2_Vtbl = IAudioSystemEffects2_Vtbl {
    base__: IAudioSystemEffects_Vtbl {
        base__: delegating::<OFF_EFFECTS>(),
    },
    GetEffectsList: effects_list,
};
