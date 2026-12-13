//! Mixer Voz y Mixer Sonido: los efectos de audio (APO) de "Mejorar voz"
//! (en un micrófono) y "Mejorar sonido" (en una salida).
//!
//! Windows carga esta DLL dentro de su motor de audio (`audiodg.exe`) y le
//! pasa el audio cada ~10 ms. Aquí solo está la capa COM: el
//! procesamiento vive en `voz-dsp`, en Rust seguro, y los ajustes en vivo en
//! `live.rs`.
//!
//! Reglas (un fallo aquí afecta al audio de todo el equipo):
//! - Ante cualquier problema el audio pasa tal cual: nunca se corta.
//! - Ningún pánico sale de la DLL: [`guard`] los atrapa en cada entrada.
//! - En tiempo real (`APOProcess`) no se reserva memoria ni se bloquea: el
//!   estado se toma con `try_lock` y, si está ocupado, el audio pasa tal cual.
//! - Los ajustes del registro se acotan antes de usarlos; en tiempo real se
//!   leen de un atómico.
//!
//! Todo el `unsafe` del efecto está en este archivo (la capa COM y la
//! memoria compartida de los medidores, [`Section`]) y en `agg.rs` (la
//! agregación COM), con su `// SAFETY:`.

#![allow(non_snake_case)]

mod agg;
mod live;

use std::ffi::c_void;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, Mutex};

use live::Live;
use voz_dsp::{Output, Settings, SoundSettings, Voice};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_INVALIDARG, E_POINTER, HANDLE,
    S_FALSE,
};
use windows::Win32::Media::Audio::Apo::{
    APO_CONNECTION_DESCRIPTOR, APO_CONNECTION_PROPERTY, APO_FLAG, APO_REG_PROPERTIES,
    APOERR_ALREADY_INITIALIZED, APOERR_ALREADY_UNLOCKED, APOERR_APO_LOCKED,
    APOERR_FORMAT_NOT_SUPPORTED, APOERR_NUM_CONNECTIONS_INVALID, APOInitBaseStruct,
    APOInitSystemEffects, BUFFER_SILENT, BUFFER_VALID, IAudioMediaType, IAudioProcessingObject,
    IAudioProcessingObject_Impl, IAudioProcessingObjectConfiguration,
    IAudioProcessingObjectConfiguration_Impl, IAudioProcessingObjectRT,
    IAudioProcessingObjectRT_Impl, IAudioSystemEffects_Impl, IAudioSystemEffects2,
    IAudioSystemEffects2_Impl, UNCOMPRESSEDAUDIOFORMAT,
};
use windows::Win32::Media::Audio::PKEY_AudioEndpoint_GUID;
use windows::Win32::System::Com::{CoTaskMemAlloc, IClassFactory, IClassFactory_Impl};
use windows::core::{BOOL, GUID, HRESULT, IUnknown, Interface, Ref, Result, implement};

/// Debe coincidir con [`ids::APO_CLSID`] (lo comprueba una prueba).
const CLSID_MIXER_VOZ: GUID = GUID::from_u128(0x52b6a394_98d5_4283_8d42_3d8747995951);
/// Debe coincidir con [`ids::SOUND_CLSID`] (lo comprueba una prueba).
const CLSID_MIXER_SONIDO: GUID = GUID::from_u128(0xed5e30a7_c85c_4051_ac13_f7dc0666cc49);

/// Cuál de los dos efectos de la DLL es.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Mejorar voz, en un micrófono.
    Voice,
    /// Mejorar sonido, en una salida.
    Sound,
}

impl Kind {
    fn from_clsid(clsid: &GUID) -> Option<Self> {
        if *clsid == CLSID_MIXER_VOZ {
            Some(Self::Voice)
        } else if *clsid == CLSID_MIXER_SONIDO {
            Some(Self::Sound)
        } else {
            None
        }
    }

    fn clsid(self) -> GUID {
        match self {
            Self::Voice => CLSID_MIXER_VOZ,
            Self::Sound => CLSID_MIXER_SONIDO,
        }
    }

    /// Lo que debe coincidir entre la entrada y la salida (`APO_FLAG`).
    fn flags(self) -> APO_FLAG {
        APO_FLAG(match self {
            Self::Voice => voz_dsp::ids::APO_FLAGS as i32,
            Self::Sound => voz_dsp::ids::SOUND_FLAGS as i32,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::Voice => "Mixer Voz",
            Self::Sound => "Mixer Sonido",
        }
    }
}

/// KSDATAFORMAT_SUBTYPE_IEEE_FLOAT: muestras en coma flotante.
const SUBTYPE_FLOAT: GUID = GUID::from_u128(0x00000003_0000_0010_8000_00aa00389b71);

/// Memoria compartida con los medidores de un micrófono para Mixer: una
/// página que el efecto escribe y Mixer solo puede leer. El protocolo (sin
/// `unsafe`) está en `voz_dsp::meter::share`.
///
/// Permisos: el sistema y el servicio local (el motor de audio) todo; los
/// usuarios con sesión abierta, solo leer. Se crea en el espacio global
/// porque el motor de audio corre en la sesión 0 y Mixer en la del usuario.
pub(crate) struct Section {
    handle: HANDLE,
    view: windows::Win32::System::Memory::MEMORY_MAPPED_VIEW_ADDRESS,
    /// Solo un efecto escribe a la vez (puede haber dos en el mismo
    /// micrófono, uno por flujo).
    busy: std::sync::atomic::AtomicBool,
}

// SAFETY: el handle y la vista son del proceso, no del hilo; la vista se
// usa solo a través de atómicos (`slots`).
unsafe impl Send for Section {}
// SAFETY: como arriba: todo acceso compartido es atómico.
unsafe impl Sync for Section {}

impl Section {
    const SDDL: &str = "D:P(A;;GA;;;SY)(A;;GA;;;LS)(A;;0x0004;;;IU)";

    /// Crea (o abre, si ya existe) la memoria. Fuera del tiempo real.
    pub fn create(name: &str) -> Option<Self> {
        use windows::Win32::Foundation::{CloseHandle, HLOCAL, INVALID_HANDLE_VALUE, LocalFree};
        use windows::Win32::Security::Authorization::{
            ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
        };
        use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
        use windows::Win32::System::Memory::{
            CreateFileMappingW, FILE_MAP_WRITE, MapViewOfFile, PAGE_READWRITE,
        };
        use windows::core::HSTRING;

        let bytes = voz_dsp::meter::share::BYTES;
        let mut sd = PSECURITY_DESCRIPTOR::default();
        // SAFETY: SDDL fijo y válido; `sd` recibe memoria que se libera abajo.
        let made = unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(Self::SDDL),
                SDDL_REVISION_1,
                &mut sd,
                None,
            )
        };
        if made.is_err() {
            return None;
        }
        let attributes = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            bInheritHandle: false.into(),
        };
        // SAFETY: memoria del sistema (sin archivo), del tamaño pedido; los
        // atributos y el nombre viven durante la llamada.
        let handle = unsafe {
            CreateFileMappingW(
                INVALID_HANDLE_VALUE,
                Some(&attributes),
                PAGE_READWRITE,
                0,
                bytes as u32,
                &HSTRING::from(name),
            )
        };
        // SAFETY: `sd` lo reservó ConvertString…, se libera una vez.
        let _ = unsafe { LocalFree(Some(HLOCAL(sd.0))) };
        let handle = handle.ok()?;
        // SAFETY: `handle` es una sección válida de al menos `bytes` bytes.
        let view = unsafe { MapViewOfFile(handle, FILE_MAP_WRITE, 0, 0, bytes) };
        if view.Value.is_null() {
            // SAFETY: handle propio, cerrado una vez.
            let _ = unsafe { CloseHandle(handle) };
            return None;
        }
        Some(Self {
            handle,
            view,
            busy: std::sync::atomic::AtomicBool::new(false),
        })
    }

    /// La página como palabras atómicas.
    pub fn slots(&self) -> &[std::sync::atomic::AtomicU32] {
        // SAFETY: la vista mide al menos `LEN` palabras, está alineada a una
        // página y vive tanto como `self`. AtomicU32 tiene la misma forma
        // que u32 y todo acceso (también desde Mixer) es atómico.
        unsafe {
            std::slice::from_raw_parts(
                self.view.Value as *const std::sync::atomic::AtomicU32,
                voz_dsp::meter::share::LEN,
            )
        }
    }

    /// Publica si nadie más lo está haciendo (nunca espera).
    pub fn publish(&self, meters: &voz_dsp::Meters) {
        use std::sync::atomic::Ordering;
        if self
            .busy
            .compare_exchange(false, true, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
        {
            voz_dsp::meter::share::write(self.slots(), meters);
            self.busy.store(false, Ordering::Release);
        }
    }
}

impl Drop for Section {
    fn drop(&mut self) {
        use windows::Win32::Foundation::CloseHandle;
        use windows::Win32::System::Memory::UnmapViewOfFile;
        // SAFETY: vista y handle propios, liberados una vez; ya nadie usa
        // `slots` (se está soltando el último dueño).
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
    }
}

/// Ejecuta `f` sin dejar que un pánico cruce a Windows.
fn guard<T>(fallback: T, f: impl FnOnce() -> T) -> T {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or(fallback)
}

// --- Entrada de la DLL --------------------------------------------------------

/// Windows pide la fábrica del efecto.
///
/// # Safety
/// COM la llama con punteros válidos o nulos (los nulos se rechazan).
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    rclsid: *const GUID,
    riid: *const GUID,
    ppv: *mut *mut c_void,
) -> HRESULT {
    guard(E_FAIL, || {
        if rclsid.is_null() || riid.is_null() || ppv.is_null() {
            return E_POINTER;
        }
        // SAFETY: no es nulo y apunta a un GUID de quien llama.
        let clsid = unsafe { *rclsid };
        // SAFETY: `ppv` no es nulo y COM lo da para escribir la respuesta.
        unsafe { *ppv = std::ptr::null_mut() };
        let Some(kind) = Kind::from_clsid(&clsid) else {
            return CLASS_E_CLASSNOTAVAILABLE;
        };
        let factory: IClassFactory = Factory(kind).into();
        // SAFETY: `riid` y `ppv` no son nulos; `query` deja en `ppv` la
        // interfaz pedida (con su referencia) o nulo.
        unsafe { factory.query(riid, ppv) }
    })
}

/// La DLL no se descarga mientras el motor de audio viva: es lo seguro.
#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    S_FALSE
}

#[implement(IClassFactory)]
struct Factory(Kind);

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        riid: *const GUID,
        ppv: *mut *mut c_void,
    ) -> Result<()> {
        guard(Err(E_FAIL.into()), || {
            if riid.is_null() || ppv.is_null() {
                return Err(E_POINTER.into());
            }
            // SAFETY: `ppv` no es nulo (comprobado arriba).
            unsafe { *ppv = std::ptr::null_mut() };
            // SAFETY: `riid` no es nulo (comprobado arriba).
            let iid = unsafe { *riid };
            let apo: IAudioProcessingObject = VozApo::new(self.0).into();
            let Some(outer) = outer.as_ref() else {
                // SAFETY: `riid` y `ppv` no son nulos.
                return unsafe { apo.query(riid, ppv) }.ok();
            };
            // Agregado (así lo crea el motor de audio): COM exige que se
            // pida IUnknown y se entrega el IUnknown no delegante.
            if iid != IUnknown::IID {
                return Err(CLASS_E_NOAGGREGATION.into());
            }
            // SAFETY: `outer` es el IUnknown del exterior, que nos contiene
            // y vive más que nosotros; `ppv` no es nulo.
            unsafe { *ppv = agg::create(outer.as_raw(), apo)? };
            Ok(())
        })
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

// --- El efecto ------------------------------------------------------------------

#[derive(Default)]
struct State {
    /// Ajustes en vivo, desde `Initialize` (uno de los dos, según el efecto).
    voice: Option<Arc<Live<Settings>>>,
    sound: Option<Arc<Live<SoundSettings>>>,
    locked: Option<Locked>,
}

/// Lo que se prepara en `LockForProcess`, fuera del tiempo real.
struct Locked {
    /// Canales de la entrada: con los que se procesa.
    channels: usize,
    /// Canales que pide la app. En un micrófono pueden ser otros (una
    /// llamada suele pedir mono a un micrófono estéreo).
    out_channels: usize,
    /// Para procesar antes de cambiar de canales; vacío si son los mismos.
    scratch: Vec<f32>,
    max_frames: usize,
    rate: f32,
    chain: Chain,
}

/// El procesamiento de cada efecto.
enum Chain {
    Voice {
        voice: Box<Voice>,
        live: Arc<Live<Settings>>,
        /// Versión de los ajustes que ya tiene `voice`.
        seen: u64,
    },
    Sound {
        output: Box<Output>,
        live: Arc<Live<SoundSettings>>,
        seen: u64,
    },
}

impl Chain {
    fn reset(&mut self) {
        match self {
            Self::Voice { voice, .. } => voice.reset(),
            Self::Sound { output, .. } => output.reset(),
        }
    }

    /// Retraso en muestras (el de la supresión de ruido en la voz).
    fn latency(&self) -> usize {
        match self {
            Self::Voice { voice, .. } => voice.latency(),
            Self::Sound { .. } => 0,
        }
    }

    /// En tiempo real: aplica ajustes nuevos y procesa `buffer`.
    fn process(&mut self, buffer: &mut [f32]) {
        match self {
            Self::Voice { voice, live, seen } => {
                if let Some(settings) = live.changed(seen) {
                    voice.apply(&settings);
                }
                let watching = live.watching();
                if watching != voice.is_metering() {
                    voice.set_metering(watching);
                }
                voice.process(buffer);
                if let Some(meters) = voice.meters() {
                    live.publish(&meters);
                }
            }
            Self::Sound { output, live, seen } => {
                if let Some(settings) = live.changed(seen) {
                    output.apply(&settings);
                }
                let watching = live.watching();
                if watching != output.is_metering() {
                    output.set_metering(watching);
                }
                output.process(buffer);
                if let Some(meters) = output.meters() {
                    live.publish(&meters);
                }
            }
        }
    }
}

#[implement(
    IAudioProcessingObject,
    IAudioProcessingObjectRT,
    IAudioProcessingObjectConfiguration,
    IAudioSystemEffects2
)]
struct VozApo {
    kind: Kind,
    state: Mutex<State>,
}

impl VozApo {
    fn new(kind: Kind) -> Self {
        Self {
            kind,
            state: Mutex::default(),
        }
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// El formato del flujo, si es uno que el efecto sabe procesar: coma
/// flotante de 32 bits, de 1 a 32 canales.
fn float_format(media: &IAudioMediaType) -> Option<UNCOMPRESSEDAUDIOFORMAT> {
    let mut format = UNCOMPRESSEDAUDIOFORMAT::default();
    // SAFETY: `format` es un destino válido del tamaño que espera Windows.
    unsafe { media.GetUncompressedAudioFormat(&mut format) }.ok()?;
    let ok = format.guidFormatType == SUBTYPE_FLOAT
        && format.dwBytesPerSampleContainer == 4
        && format.dwValidBitsPerSample == 32
        && (1..=32).contains(&format.dwSamplesPerFrame)
        && format.fFramesPerSecond.is_finite()
        && format.fFramesPerSecond > 0.0;
    ok.then_some(format)
}

/// Pasa `src` (de `from` canales) a `dst` (de `to`): a mono, la media; desde
/// mono, el mismo sonido en todos; si no, canal a canal y silencio en los que
/// sobren. En tiempo real: no reserva memoria ni puede fallar.
fn convert_channels(src: &[f32], from: usize, dst: &mut [f32], to: usize) {
    if from == 0 || to == 0 {
        return;
    }
    for (input, output) in src.chunks_exact(from).zip(dst.chunks_exact_mut(to)) {
        if to == 1 {
            output.fill(input.iter().sum::<f32>() / from as f32);
        } else if from == 1 {
            output.fill(input.iter().sum());
        } else {
            for (i, slot) in output.iter_mut().enumerate() {
                *slot = input.get(i).copied().unwrap_or(0.0);
            }
        }
    }
}

/// GUID del micrófono donde está el efecto, de los datos de `Initialize`
/// (APOInitSystemEffects y sus sucesores empiezan igual). `None` si Windows
/// no lo da: entonces valen los ajustes generales.
///
/// # Safety
/// `data` apunta a `size` bytes válidos durante la llamada.
unsafe fn endpoint_guid(size: u32, data: *const u8) -> Option<String> {
    if (size as usize) < size_of::<APOInitSystemEffects>() {
        return None;
    }
    // SAFETY: hay bytes suficientes para la estructura (comprobado) y Windows
    // la da alineada. Se toma prestada: sus interfaces son de Windows
    // (ManuallyDrop, no se sueltan aquí).
    let init = unsafe { &*data.cast::<APOInitSystemEffects>() };
    let props = init.pAPOEndpointProperties.as_ref()?;
    // SAFETY: llamada COM normal con una clave constante.
    let value = unsafe { props.GetValue(&PKEY_AudioEndpoint_GUID) }.ok()?;
    voz_dsp::ids::mic_guid(&value.to_string())
}

/// UTF-16 terminado en cero, recortado al tamaño del campo.
fn wide<const N: usize>(text: &str) -> [u16; N] {
    let mut out = [0u16; N];
    for (slot, unit) in out.iter_mut().zip(text.encode_utf16().take(N - 1)) {
        *slot = unit;
    }
    out
}

impl IAudioProcessingObject_Impl for VozApo_Impl {
    fn Reset(&self) -> Result<()> {
        guard(Ok(()), || {
            if let Some(locked) = self.state().locked.as_mut() {
                locked.chain.reset();
            }
            Ok(())
        })
    }

    /// El retraso de la supresión de ruido, en unidades de 100 ns.
    fn GetLatency(&self) -> Result<i64> {
        guard(Ok(0), || {
            let state = self.state();
            Ok(state.locked.as_ref().map_or(0, |l| {
                (l.chain.latency() as f64 / f64::from(l.rate) * 1e7) as i64
            }))
        })
    }

    fn GetRegistrationProperties(&self) -> Result<*mut APO_REG_PROPERTIES> {
        guard(Err(E_FAIL.into()), || {
            let props = APO_REG_PROPERTIES {
                clsid: self.kind.clsid(),
                Flags: self.kind.flags(),
                szFriendlyName: wide(self.kind.name()),
                szCopyrightInfo: wide("Mixer (MIT)"),
                u32MajorVersion: 1,
                u32MinorVersion: 0,
                u32MinInputConnections: 1,
                u32MaxInputConnections: 1,
                u32MinOutputConnections: 1,
                u32MaxOutputConnections: 1,
                u32MaxInstances: u32::MAX,
                u32NumAPOInterfaces: 1,
                iidAPOInterfaceList: [IAudioProcessingObject::IID],
            };
            // SAFETY: memoria de COM del tamaño exacto; quien llama la libera
            // con CoTaskMemFree. Se escribe entera antes de devolverla.
            unsafe {
                let ptr =
                    CoTaskMemAlloc(size_of::<APO_REG_PROPERTIES>()).cast::<APO_REG_PROPERTIES>();
                if ptr.is_null() {
                    return Err(windows::Win32::Foundation::E_OUTOFMEMORY.into());
                }
                ptr.write(props);
                Ok(ptr)
            }
        })
    }

    fn Initialize(&self, size: u32, data: *const u8) -> Result<()> {
        guard(Err(E_FAIL.into()), || {
            if data.is_null() || (size as usize) < size_of::<APOInitBaseStruct>() {
                return Err(E_INVALIDARG.into());
            }
            let mut state = self.state();
            if state.voice.is_some() || state.sound.is_some() {
                return Err(APOERR_ALREADY_INITIALIZED.into());
            }
            // SAFETY: `data` no es nulo y tiene `size` bytes (lo da Windows).
            let endpoint = unsafe { endpoint_guid(size, data) };
            match self.kind {
                Kind::Voice => state.voice = Some(Live::new(endpoint)),
                Kind::Sound => state.sound = Some(Live::new(endpoint)),
            }
            Ok(())
        })
    }

    fn IsInputFormatSupported(
        &self,
        _opposite: Ref<IAudioMediaType>,
        requested: Ref<IAudioMediaType>,
    ) -> Result<IAudioMediaType> {
        guard(Err(E_FAIL.into()), || {
            let requested = requested.ok()?;
            let ok = float_format(requested).is_some();
            match ok {
                true => Ok(requested.clone()),
                false => Err(APOERR_FORMAT_NOT_SUPPORTED.into()),
            }
        })
    }

    fn IsOutputFormatSupported(
        &self,
        opposite: Ref<IAudioMediaType>,
        requested: Ref<IAudioMediaType>,
    ) -> Result<IAudioMediaType> {
        self.IsInputFormatSupported(opposite, requested)
    }

    fn GetInputChannelCount(&self) -> Result<u32> {
        guard(Ok(0), || {
            Ok(self
                .state()
                .locked
                .as_ref()
                .map_or(0, |l| l.channels as u32))
        })
    }
}

impl IAudioProcessingObjectConfiguration_Impl for VozApo_Impl {
    fn LockForProcess(
        &self,
        inputs: u32,
        input: *const *const APO_CONNECTION_DESCRIPTOR,
        outputs: u32,
        output: *const *const APO_CONNECTION_DESCRIPTOR,
    ) -> Result<()> {
        guard(Err(E_FAIL.into()), || {
            if inputs != 1 || outputs != 1 || input.is_null() || output.is_null() {
                return Err(APOERR_NUM_CONNECTIONS_INVALID.into());
            }
            // SAFETY: Windows da una lista de `inputs`/`outputs` (= 1)
            // punteros a descriptores válidos durante esta llamada.
            let (input, output) = unsafe { (*input, *output) };
            if input.is_null() || output.is_null() {
                return Err(E_POINTER.into());
            }
            // SAFETY: no son nulos y apuntan a descriptores de Windows.
            let (input, output) = unsafe { (&*input, &*output) };
            let (Some(in_media), Some(out_media)) = (&*input.pFormat, &*output.pFormat) else {
                return Err(E_POINTER.into());
            };
            let (Some(in_fmt), Some(out_fmt)) = (float_format(in_media), float_format(out_media))
            else {
                return Err(APOERR_FORMAT_NOT_SUPPORTED.into());
            };
            // En un micrófono, si la app pide otros canales, Windows espera que
            // los cambie el efecto: negarse dejaría a la app sin micrófono.
            let same_channels = in_fmt.dwSamplesPerFrame == out_fmt.dwSamplesPerFrame;
            if (!same_channels && self.kind != Kind::Voice)
                || in_fmt.fFramesPerSecond != out_fmt.fFramesPerSecond
                || output.u32MaxFrameCount < input.u32MaxFrameCount
            {
                return Err(APOERR_FORMAT_NOT_SUPPORTED.into());
            }
            let channels = in_fmt.dwSamplesPerFrame as usize;
            let max_frames = input.u32MaxFrameCount as usize;
            let rate = in_fmt.fFramesPerSecond;
            let mut state = self.state();
            if state.locked.is_some() {
                return Err(APOERR_APO_LOCKED.into());
            }
            let chain = match self.kind {
                Kind::Voice => {
                    // Sin `Initialize` (no debería pasar) valen los ajustes generales.
                    let live = state.voice.get_or_insert_with(|| Live::new(None)).clone();
                    let seen = live.version();
                    let voice = Voice::new(rate, channels, live.get())
                        .ok_or(APOERR_FORMAT_NOT_SUPPORTED)?;
                    live.mark_loaded();
                    Chain::Voice {
                        voice: Box::new(voice),
                        live,
                        seen,
                    }
                }
                Kind::Sound => {
                    let live = state.sound.get_or_insert_with(|| Live::new(None)).clone();
                    let seen = live.version();
                    let output = Output::new(rate, channels, &live.get())
                        .ok_or(APOERR_FORMAT_NOT_SUPPORTED)?;
                    live.mark_loaded();
                    Chain::Sound {
                        output: Box::new(output),
                        live,
                        seen,
                    }
                }
            };
            state.locked = Some(Locked {
                channels,
                out_channels: out_fmt.dwSamplesPerFrame as usize,
                scratch: match same_channels {
                    true => Vec::new(),
                    false => vec![0.0; max_frames.saturating_mul(channels)],
                },
                max_frames,
                rate,
                chain,
            });
            Ok(())
        })
    }

    fn UnlockForProcess(&self) -> Result<()> {
        guard(Ok(()), || match self.state().locked.take() {
            Some(_) => Ok(()),
            None => Err(APOERR_ALREADY_UNLOCKED.into()),
        })
    }
}

impl IAudioProcessingObjectRT_Impl for VozApo_Impl {
    fn APOProcess(
        &self,
        inputs: u32,
        input: *const *const APO_CONNECTION_PROPERTY,
        outputs: u32,
        output: *mut *mut APO_CONNECTION_PROPERTY,
    ) {
        guard((), || {
            if inputs != 1 || outputs != 1 || input.is_null() || output.is_null() {
                return;
            }
            // SAFETY: Windows da un puntero válido a cada conexión (1 y 1)
            // durante esta llamada; se comprueban los nulos.
            let (input, output) = unsafe { (*input, *output) };
            if input.is_null() || output.is_null() {
                return;
            }
            // SAFETY: no son nulos; Windows no los usa mientras procesamos.
            let (input, output) = unsafe { (&*input, &mut *output) };
            // Sin bloquear: si el estado está ocupado el audio pasa tal cual.
            let mut state = self.state.try_lock().ok();
            let locked = state.as_mut().and_then(|s| s.locked.as_mut());
            let Some(locked) = locked else {
                return;
            };
            let frames = (input.u32ValidFrameCount as usize).min(locked.max_frames);
            let len = frames * locked.channels;
            output.u32ValidFrameCount = frames as u32;
            output.u32BufferFlags = BUFFER_VALID;
            if input.pBuffer == 0 || output.pBuffer == 0 || len == 0 {
                return;
            }
            if locked.out_channels != locked.channels {
                let Some(work) = locked.scratch.get_mut(..len) else {
                    return;
                };
                if input.u32BufferFlags == BUFFER_SILENT {
                    work.fill(0.0);
                } else {
                    // SAFETY: la entrada tiene al menos `max_frames` cuadros
                    // de `channels` muestras f32 y `frames` está acotado a
                    // eso. `work` es memoria propia: no se pisan.
                    let src =
                        unsafe { std::slice::from_raw_parts(input.pBuffer as *const f32, len) };
                    work.copy_from_slice(src);
                }
                locked.chain.process(work);
                let out_len = frames * locked.out_channels;
                // SAFETY: la salida tiene al menos `max_frames` cuadros de
                // `out_channels` muestras f32 (lo dijo en LockForProcess). La
                // entrada ya no se usa, así que da igual si son el mismo búfer.
                let out =
                    unsafe { std::slice::from_raw_parts_mut(output.pBuffer as *mut f32, out_len) };
                convert_channels(work, locked.channels, out, locked.out_channels);
                return;
            }
            // SAFETY: los búferes de Windows tienen al menos `max_frames`
            // cuadros de `channels` muestras f32 (lo dijo en LockForProcess)
            // y `frames` está acotado a eso. Si son distintos no se pisan
            // (el efecto no se declaró "en el sitio").
            let out = unsafe { std::slice::from_raw_parts_mut(output.pBuffer as *mut f32, len) };
            if input.u32BufferFlags == BUFFER_SILENT {
                // Silencio: su contenido no vale, se procesan ceros (el
                // retraso todavía guarda audio de antes).
                out.fill(0.0);
            } else if input.pBuffer != output.pBuffer {
                // SAFETY: como arriba, para el búfer de entrada.
                let src = unsafe { std::slice::from_raw_parts(input.pBuffer as *const f32, len) };
                out.copy_from_slice(src);
            }
            locked.chain.process(out);
        });
    }

    fn CalcInputFrames(&self, frames: u32) -> u32 {
        frames
    }

    fn CalcOutputFrames(&self, frames: u32) -> u32 {
        frames
    }
}

impl IAudioSystemEffects_Impl for VozApo_Impl {}

impl IAudioSystemEffects2_Impl for VozApo_Impl {
    /// Sin efectos que Windows deba mostrar o controlar.
    fn GetEffectsList(&self, ids: *mut *mut GUID, count: *mut u32, _event: HANDLE) -> Result<()> {
        if ids.is_null() || count.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: no son nulos y Windows los da para escribir la respuesta.
        unsafe {
            *ids = std::ptr::null_mut();
            *count = 0;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use voz_dsp::ids;
    use windows::Win32::Media::Audio::Apo::{
        APO_CONNECTION_BUFFER_TYPE_ALLOCATED, IAudioMediaType_Impl, IAudioSystemEffects,
    };
    use windows::Win32::Media::Audio::WAVEFORMATEX;
    use windows::Win32::System::Com::CoTaskMemFree;

    #[test]
    fn el_clsid_coincide_con_el_del_ayudante() {
        let text = ids::APO_CLSID.trim_matches(['{', '}']);
        assert_eq!(GUID::try_from(text).unwrap(), CLSID_MIXER_VOZ);
        let text = ids::SOUND_CLSID.trim_matches(['{', '}']);
        assert_eq!(GUID::try_from(text).unwrap(), CLSID_MIXER_SONIDO);
    }

    #[test]
    fn la_interfaz_registrada_es_la_del_efecto() {
        let text = ids::APO_INTERFACE.trim_matches(['{', '}']);
        assert_eq!(GUID::try_from(text).unwrap(), IAudioProcessingObject::IID);
    }

    #[test]
    fn nombres_recortados_y_terminados_en_cero() {
        let name: [u16; 4] = wide("Mixer Voz");
        assert_eq!(name, [b'M' as u16, b'i' as u16, b'x' as u16, 0]);
    }

    /// Lo que haría el motor de audio: formato de prueba hecho a mano.
    #[implement(IAudioMediaType)]
    struct FakeType(UNCOMPRESSEDAUDIOFORMAT);

    impl IAudioMediaType_Impl for FakeType_Impl {
        fn IsCompressedFormat(&self) -> Result<BOOL> {
            Ok(false.into())
        }
        fn IsEqual(&self, _other: Ref<IAudioMediaType>) -> Result<u32> {
            Ok(0)
        }
        fn GetAudioFormat(&self) -> *mut WAVEFORMATEX {
            std::ptr::null_mut()
        }
        fn GetUncompressedAudioFormat(&self, out: *mut UNCOMPRESSEDAUDIOFORMAT) -> Result<()> {
            // SAFETY: el efecto pasa un destino válido.
            unsafe { *out = self.0 };
            Ok(())
        }
    }

    fn media(float: bool, channels: u32) -> IAudioMediaType {
        FakeType(UNCOMPRESSEDAUDIOFORMAT {
            guidFormatType: if float { SUBTYPE_FLOAT } else { GUID::zeroed() },
            dwSamplesPerFrame: channels,
            dwBytesPerSampleContainer: if float { 4 } else { 2 },
            dwValidBitsPerSample: if float { 32 } else { 16 },
            fFramesPerSecond: 48_000.0,
            dwChannelMask: 3,
        })
        .into()
    }

    fn descriptor(media: &IAudioMediaType, frames: u32) -> APO_CONNECTION_DESCRIPTOR {
        APO_CONNECTION_DESCRIPTOR {
            Type: APO_CONNECTION_BUFFER_TYPE_ALLOCATED,
            pBuffer: 0,
            u32MaxFrameCount: frames,
            pFormat: std::mem::ManuallyDrop::new(Some(media.clone())),
            u32Signature: 0,
        }
    }

    fn create() -> IAudioProcessingObject {
        create_kind(Kind::Voice)
    }

    fn create_kind(kind: Kind) -> IAudioProcessingObject {
        let factory: IClassFactory = Factory(kind).into();
        // SAFETY: llamada COM normal, sin agregación.
        unsafe { factory.CreateInstance(None) }.unwrap()
    }

    #[test]
    fn el_efecto_de_sonido_se_prepara_y_procesa() {
        let apo = create_kind(Kind::Sound);
        // SAFETY: COM normal; Windows libera las propiedades con CoTaskMemFree.
        unsafe {
            let props = apo.GetRegistrationProperties().unwrap();
            assert_eq!((*props).clsid, CLSID_MIXER_SONIDO);
            CoTaskMemFree(Some(props as *const c_void));
        }
        lock(&apo, true).unwrap();
        let input: Vec<f32> = (0..960).map(|i| (i as f32 * 0.05).sin() * 0.5).collect();
        let mut out = vec![0.0; 960];
        assert_eq!(process(&apo, &input, &mut out, false), 480);
        assert!(out.iter().zip(&input).all(|(a, b)| (a - b).abs() < 1e-4), "neutro al empezar");
    }

    fn lock(apo: &IAudioProcessingObject, float: bool) -> Result<()> {
        lock_channels(apo, float, 2, 2)
    }

    fn lock_channels(apo: &IAudioProcessingObject, float: bool, from: u32, to: u32) -> Result<()> {
        let mut input = descriptor(&media(float, from), 480);
        let mut output = descriptor(&media(float, to), 480);
        let ins = [&raw const input];
        let outs = [&raw const output];
        let config: IAudioProcessingObjectConfiguration = apo.cast().unwrap();
        // SAFETY: listas de 1 descriptor válido durante la llamada.
        let result = unsafe { config.LockForProcess(&ins, &outs) };
        // SAFETY: cada descriptor se suelta una sola vez.
        unsafe {
            std::mem::ManuallyDrop::drop(&mut input.pFormat);
            std::mem::ManuallyDrop::drop(&mut output.pFormat);
        }
        result
    }

    fn process(apo: &IAudioProcessingObject, input: &[f32], out: &mut [f32], silent: bool) -> u32 {
        process_channels(apo, input, 2, out, silent)
    }

    fn process_channels(
        apo: &IAudioProcessingObject,
        input: &[f32],
        from: usize,
        out: &mut [f32],
        silent: bool,
    ) -> u32 {
        let rt: IAudioProcessingObjectRT = apo.cast().unwrap();
        let input = APO_CONNECTION_PROPERTY {
            pBuffer: input.as_ptr() as usize,
            u32ValidFrameCount: (input.len() / from) as u32,
            u32BufferFlags: if silent { BUFFER_SILENT } else { BUFFER_VALID },
            u32Signature: 0,
        };
        let mut output = APO_CONNECTION_PROPERTY {
            pBuffer: out.as_mut_ptr() as usize,
            ..Default::default()
        };
        let ins = [&raw const input];
        let mut outs = [&raw mut output];
        // SAFETY: búferes de prueba del tamaño anunciado.
        unsafe { rt.APOProcess(1, ins.as_ptr(), 1, outs.as_mut_ptr()) };
        output.u32ValidFrameCount
    }

    #[test]
    fn cambia_de_canales() {
        let mut mono = [9.0; 2];
        convert_channels(&[0.2, 0.4, -1.0, 1.0], 2, &mut mono, 1);
        assert!((mono[0] - 0.3).abs() < 1e-6 && mono[1] == 0.0);
        let mut stereo = [9.0; 4];
        convert_channels(&[0.5, -0.25], 1, &mut stereo, 2);
        assert_eq!(stereo, [0.5, 0.5, -0.25, -0.25]);
        let mut four = [9.0; 4];
        convert_channels(&[0.1, 0.2], 2, &mut four, 4);
        assert_eq!(four, [0.1, 0.2, 0.0, 0.0]);
        let mut two = [9.0; 2];
        convert_channels(&[0.1, 0.2, 0.3, 0.4], 4, &mut two, 2);
        assert_eq!(two, [0.1, 0.2]);
    }

    /// WhatsApp pide mono a un micrófono estéreo: negarse lo dejaba sin
    /// micrófono. Y al revés.
    #[test]
    fn el_microfono_se_abre_con_otros_canales() {
        for (from, to) in [(2_usize, 1_usize), (1, 2)] {
            let apo = create();
            lock_channels(&apo, true, from as u32, to as u32).unwrap();
            // SAFETY: llamada COM normal.
            assert_eq!(unsafe { apo.GetInputChannelCount() }.unwrap(), from as u32);
            // Un tono de 1 kHz igual en todos los canales.
            let input: Vec<f32> = (0..480 * from)
                .map(|i| ((i / from) as f32 * std::f32::consts::TAU / 48.0).sin() * 0.25)
                .collect();
            // Muestras de más: no se debe escribir fuera de lo anunciado.
            let mut out = vec![9.0_f32; 480 * to + 8];
            for _ in 0..50 {
                assert_eq!(process_channels(&apo, &input, from, &mut out, false), 480);
            }
            let (sound, rest) = out.split_at(480 * to);
            let peak = sound.iter().fold(0.0_f32, |m, s| m.max(s.abs()));
            assert!((0.1..0.5).contains(&peak), "{from}->{to}: {peak}");
            assert!(sound.chunks_exact(to).all(|c| c.iter().all(|s| *s == c[0])));
            assert!(rest.iter().all(|s| *s == 9.0));
        }
        // El de las salidas va después de la mezcla: ahí no cambian.
        assert!(lock_channels(&create_kind(Kind::Sound), true, 2, 1).is_err());
    }

    #[test]
    fn se_crea_y_responde_como_un_efecto_de_windows() {
        let apo = create();
        // Todas las interfaces que pide el motor de audio.
        assert!(apo.cast::<IAudioProcessingObjectRT>().is_ok());
        assert!(apo.cast::<IAudioProcessingObjectConfiguration>().is_ok());
        assert!(apo.cast::<IAudioSystemEffects>().is_ok());
        assert!(apo.cast::<IAudioSystemEffects2>().is_ok());

        // SAFETY: devuelve memoria de COM que se libera aquí.
        unsafe {
            let props = apo.GetRegistrationProperties().unwrap();
            assert_eq!((*props).clsid, CLSID_MIXER_VOZ);
            assert_eq!((*props).iidAPOInterfaceList[0], IAudioProcessingObject::IID);
            CoTaskMemFree(Some(props as *const c_void));
        }

        let init = APOInitBaseStruct {
            cbSize: size_of::<APOInitBaseStruct>() as u32,
            clsid: CLSID_MIXER_VOZ,
        };
        // SAFETY: `init` vive durante las llamadas y se lee como bytes.
        unsafe {
            let bytes = std::slice::from_raw_parts(
                (&raw const init).cast::<u8>(),
                size_of::<APOInitBaseStruct>(),
            );
            assert!(apo.Initialize(&bytes[..4]).is_err(), "demasiado corto");
            apo.Initialize(bytes).unwrap();
            assert!(apo.Initialize(bytes).is_err(), "solo una vez");
        }
    }

    #[test]
    fn solo_acepta_coma_flotante() {
        let apo = create();
        // SAFETY: llamadas COM con formatos válidos.
        unsafe {
            assert!(apo.IsInputFormatSupported(None, &media(true, 2)).is_ok());
            assert!(apo.IsInputFormatSupported(None, &media(false, 2)).is_err());
            assert!(apo.IsOutputFormatSupported(None, &media(true, 1)).is_ok());
        }
        assert!(lock(&apo, false).is_err());
    }

    #[test]
    fn filtra_el_audio_y_respeta_el_silencio() {
        let apo = create();
        lock(&apo, true).unwrap();
        assert!(lock(&apo, true).is_err(), "no se bloquea dos veces");
        // SAFETY: llamada COM normal.
        assert_eq!(unsafe { apo.GetInputChannelCount() }.unwrap(), 2);

        // Continua (0,5) en estéreo: el filtro de graves la quita.
        let input = vec![0.5_f32; 960];
        let mut out = vec![9.0_f32; 960];
        for _ in 0..100 {
            assert_eq!(process(&apo, &input, &mut out, false), 480);
        }
        assert!(out.iter().all(|s| s.abs() < 1e-3), "{}", out[0]);

        // Silencio: se marca como silencio y no se toca nada más.
        let mut out = vec![7.0_f32; 960];
        assert_eq!(process(&apo, &input, &mut out, true), 480);

        // Más cuadros de los anunciados: se acota, no se sale del búfer.
        let big = vec![0.1_f32; 2_000];
        let mut out = vec![0.0_f32; 2_000];
        assert_eq!(process(&apo, &big, &mut out, false), 480);
        assert!(out[960..].iter().all(|s| *s == 0.0));

        let config: IAudioProcessingObjectConfiguration = apo.cast().unwrap();
        // SAFETY: llamadas COM normales.
        unsafe {
            config.UnlockForProcess().unwrap();
            assert!(config.UnlockForProcess().is_err());
        }
    }

    #[test]
    fn sin_bloquear_el_audio_pasa_sin_tocar() {
        let apo = create();
        let input = vec![0.5_f32; 960];
        let mut out = vec![3.0_f32; 960];
        assert_eq!(process(&apo, &input, &mut out, false), 0);
        assert!(out.iter().all(|s| *s == 3.0));
    }

    #[test]
    fn la_dll_solo_entrega_su_propio_efecto() {
        let mut ppv = std::ptr::null_mut();
        let other = GUID::zeroed();
        // SAFETY: punteros válidos de prueba.
        unsafe {
            let hr = DllGetClassObject(&other, &IClassFactory::IID, &mut ppv);
            assert_eq!(hr, CLASS_E_CLASSNOTAVAILABLE);
            assert!(ppv.is_null());
            let hr = DllGetClassObject(&CLSID_MIXER_VOZ, &IClassFactory::IID, &mut ppv);
            assert!(hr.is_ok() && !ppv.is_null());
            drop(IClassFactory::from_raw(ppv));
            assert_eq!(
                DllGetClassObject(std::ptr::null(), &IClassFactory::IID, &mut ppv),
                E_POINTER
            );
        }
    }

    /// Exterior de prueba: delega todo al interior y cuenta referencias,
    /// como haría el motor de audio.
    mod outer {
        use super::*;
        use std::sync::atomic::{AtomicPtr, AtomicU32, Ordering};
        use windows::core::IUnknown_Vtbl;

        pub static INNER: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
        pub static REFS: AtomicU32 = AtomicU32::new(1);

        unsafe extern "system" fn query(
            _: *mut c_void,
            iid: *const GUID,
            out: *mut *mut c_void,
        ) -> HRESULT {
            let inner = INNER.load(Ordering::SeqCst);
            // SAFETY: `inner` es el IUnknown no delegante, vivo en la prueba.
            unsafe { ((**inner.cast::<*const IUnknown_Vtbl>()).QueryInterface)(inner, iid, out) }
        }
        unsafe extern "system" fn add_ref(_: *mut c_void) -> u32 {
            REFS.fetch_add(1, Ordering::SeqCst) + 1
        }
        unsafe extern "system" fn release(_: *mut c_void) -> u32 {
            REFS.fetch_sub(1, Ordering::SeqCst) - 1
        }
        pub static VTBL: IUnknown_Vtbl = IUnknown_Vtbl {
            QueryInterface: query,
            AddRef: add_ref,
            Release: release,
        };
        #[repr(C)]
        pub struct Outer(pub &'static IUnknown_Vtbl);
    }

    #[test]
    fn funciona_agregado_como_lo_crea_windows() {
        use std::sync::atomic::Ordering;
        let mut fake = outer::Outer(&outer::VTBL);
        let outer_ptr = (&raw mut fake).cast::<c_void>();
        // SAFETY: `fake` es un IUnknown válido mientras dura la prueba.
        let outer_unknown = unsafe { IUnknown::from_raw_borrowed(&outer_ptr) }.unwrap();

        let factory: IClassFactory = Factory(Kind::Voice).into();
        // Pedir otra cosa que IUnknown estando agregado es un error de COM.
        // SAFETY: llamadas COM con punteros válidos.
        unsafe {
            let mut ppv = std::ptr::null_mut();
            let wrong = (factory.vtable().CreateInstance)(
                factory.as_raw(),
                outer_unknown.as_raw(),
                &IAudioProcessingObject::IID,
                &mut ppv,
            );
            assert!(wrong.is_err() && ppv.is_null());
        }
        let mut inner = std::ptr::null_mut();
        // SAFETY: como arriba.
        unsafe {
            (factory.vtable().CreateInstance)(
                factory.as_raw(),
                outer_ptr,
                &IUnknown::IID,
                &mut inner,
            )
            .ok()
            .unwrap();
        }
        assert!(!inner.is_null());
        outer::INNER.store(inner, Ordering::SeqCst);

        // Pedir el efecto al IUnknown interior; las referencias van al exterior.
        let before = outer::REFS.load(Ordering::SeqCst);
        let mut raw = std::ptr::null_mut();
        // SAFETY: `inner` es el IUnknown no delegante.
        unsafe {
            let unknown = IUnknown::from_raw_borrowed(&inner).unwrap();
            unknown
                .query(&IAudioProcessingObject::IID, &mut raw)
                .ok()
                .unwrap();
        }
        assert_eq!(outer::REFS.load(Ordering::SeqCst), before + 1);
        // SAFETY: `raw` es una interfaz con una referencia (del exterior).
        let apo = unsafe { IAudioProcessingObject::from_raw(raw) };

        // Todo el camino del motor de audio, a través del contenedor.
        assert!(apo.cast::<IAudioSystemEffects>().is_ok());
        lock(&apo, true).unwrap();
        let input = vec![0.5_f32; 960];
        let mut out = vec![9.0_f32; 960];
        for _ in 0..100 {
            assert_eq!(process(&apo, &input, &mut out, false), 480);
        }
        assert!(out.iter().all(|s| s.abs() < 1e-3));
        drop(apo);
        assert_eq!(
            outer::REFS.load(Ordering::SeqCst),
            before,
            "referencias en equilibrio"
        );

        // El exterior suelta el interior: se libera el contenedor.
        // SAFETY: última referencia del IUnknown no delegante.
        unsafe { drop(IUnknown::from_raw(inner)) };
    }
}
