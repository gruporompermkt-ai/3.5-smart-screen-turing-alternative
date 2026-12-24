//! Leitura dos recursos do PC.
//!
//! Usa só o que já vem no Windows (contadores de desempenho) e no driver oficial da NVIDIA
//! (nvml.dll). Não instala driver nem precisa de administrador.

use std::ffi::{c_char, c_void, CStr};
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW};
use windows_sys::Win32::System::LibraryLoader::{
    GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
};
use windows_sys::Win32::System::Performance::*;
use windows_sys::Win32::System::SystemInformation::{
    GetLocalTime, GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX,
};

const DRIVE_FIXED: u32 = 3;
/// Tamanho e versão que a NVIDIA pede no começo da estrutura de memória.
const NVML_MEMORY_V2: u64 = 40 | 2 << 24;
/// Deixa passar de 100%: em turbo, o processador trabalha acima da frequência base.
const PDH_FMT_NOCAP100: u32 = 0x8000;

#[derive(Clone, Debug, Default)]
pub struct Sample {
    pub cpu: Option<f32>,
    /// Uso de cada núcleo, em %.
    pub cores: Vec<f32>,
    pub cpu_mhz: Option<f32>,
    /// Usado e total, em bytes.
    pub ram: Option<(u64, u64)>,
    pub gpu: Option<GpuSample>,
    pub disks: Vec<Disk>,
    /// Bytes por segundo recebidos e enviados.
    pub net: Option<(f32, f32)>,
    /// Conexões de rede do PC, para escolher no editor.
    pub net_names: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct GpuSample {
    pub name: String,
    pub usage: Option<f32>,
    pub temperature: Option<f32>,
    pub watts: Option<f32>,
    /// Maior consumo permitido, em watts.
    pub watts_limit: Option<f32>,
    pub mhz: Option<f32>,
    pub fan: Option<f32>,
    pub vram: Option<(u64, u64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Disk {
    pub letter: char,
    /// Tempo ocupado, em %: o mesmo número do Gerenciador de Tarefas.
    pub busy: f32,
    pub bytes_per_sec: f32,
    /// Livre e total, em bytes.
    pub space: Option<(u64, u64)>,
}

/// Texto no formato que as funções do Windows esperam.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

/// Contador aberto pelo Windows. O número é o identificador que ele devolve.
struct Counter(isize);

impl Counter {
    /// Nome e valor de cada instância. Vazio enquanto não houver duas leituras para comparar.
    fn values(&self) -> Vec<(String, f32)> {
        let format = PDH_FMT_DOUBLE | PDH_FMT_NOCAP100;
        let (mut bytes, mut count) = (0, 0);
        unsafe {
            let status =
                PdhGetFormattedCounterArrayW(self.0, format, &mut bytes, &mut count, null_mut());
            if status != PDH_MORE_DATA {
                return Vec::new();
            }
            // Vec<u64> garante o alinhamento que a estrutura pede.
            let mut buffer = vec![0u64; (bytes as usize).div_ceil(8)];
            let items = buffer.as_mut_ptr().cast::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            if PdhGetFormattedCounterArrayW(self.0, format, &mut bytes, &mut count, items) != 0 {
                return Vec::new();
            }
            std::slice::from_raw_parts(items, count as usize)
                .iter()
                .filter(|i| matches!(i.FmtValue.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA))
                .map(|i| {
                    let len = (0..).take_while(|&n| *i.szName.add(n) != 0).count();
                    let name = std::slice::from_raw_parts(i.szName, len);
                    (String::from_utf16_lossy(name), i.FmtValue.Anonymous.doubleValue as f32)
                })
                .collect()
        }
    }

    fn total(&self) -> Option<f32> {
        self.values().into_iter().find(|(name, _)| name == "_Total").map(|(_, v)| v)
    }
}

struct Counters {
    query: isize,
    cpu: Counter,
    cpu_boost: Counter,
    cpu_base_mhz: Counter,
    disk_idle: Counter,
    disk_bytes: Counter,
    received: Counter,
    sent: Counter,
}

impl Counters {
    fn open() -> Option<Self> {
        unsafe {
            let mut query = 0;
            if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
                return None;
            }
            // Os nomes em inglês funcionam em qualquer idioma do Windows com esta função.
            let add = |path: &str| {
                let mut counter = 0;
                let status = PdhAddEnglishCounterW(query, wide(path).as_ptr(), 0, &mut counter);
                (status == 0).then_some(Counter(counter))
            };
            Some(Counters {
                query,
                cpu: add(r"\Processor Information(*)\% Processor Utility")?,
                cpu_boost: add(r"\Processor Information(*)\% Processor Performance")?,
                cpu_base_mhz: add(r"\Processor Information(*)\Processor Frequency")?,
                disk_idle: add(r"\PhysicalDisk(*)\% Idle Time")?,
                disk_bytes: add(r"\PhysicalDisk(*)\Disk Bytes/sec")?,
                received: add(r"\Network Interface(*)\Bytes Received/sec")?,
                sent: add(r"\Network Interface(*)\Bytes Sent/sec")?,
            })
        }
    }
}

type Device = *mut c_void;

/// Biblioteca de monitoramento que vem com o driver da NVIDIA.
struct Nvml {
    device: Device,
    name: String,
    usage: unsafe extern "C" fn(Device, *mut [u32; 2]) -> i32,
    memory: unsafe extern "C" fn(Device, *mut [u64; 5]) -> i32,
    temperature: unsafe extern "C" fn(Device, u32, *mut u32) -> i32,
    power: unsafe extern "C" fn(Device, *mut u32) -> i32,
    /// Estes faltam em algumas placas e drivers antigos.
    clock: Option<unsafe extern "C" fn(Device, u32, *mut u32) -> i32>,
    fan: Option<unsafe extern "C" fn(Device, *mut u32) -> i32>,
    limit: Option<unsafe extern "C" fn(Device, *mut u32) -> i32>,
}

impl Nvml {
    fn open() -> Option<Self> {
        unsafe {
            // Só aceita a DLL da pasta do sistema, nunca uma de mesmo nome em outra pasta.
            let dll = LoadLibraryExW(wide("nvml.dll").as_ptr(), null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
            if dll.is_null() {
                return None;
            }
            macro_rules! function {
                ($name:literal) => {
                    std::mem::transmute(GetProcAddress(dll, concat!($name, "\0").as_ptr())?)
                };
            }
            macro_rules! optional {
                ($name:literal) => {
                    std::mem::transmute(GetProcAddress(dll, concat!($name, "\0").as_ptr()))
                };
            }
            let init: unsafe extern "C" fn() -> i32 = function!("nvmlInit_v2");
            let by_index: unsafe extern "C" fn(u32, *mut Device) -> i32 =
                function!("nvmlDeviceGetHandleByIndex_v2");
            let get_name: unsafe extern "C" fn(Device, *mut c_char, u32) -> i32 =
                function!("nvmlDeviceGetName");

            let mut device = null_mut();
            if init() != 0 || by_index(0, &mut device) != 0 {
                return None;
            }
            let mut text = [0 as c_char; 96];
            get_name(device, text.as_mut_ptr(), text.len() as u32 - 1);
            Some(Nvml {
                device,
                name: short_name(&CStr::from_ptr(text.as_ptr()).to_string_lossy()),
                usage: function!("nvmlDeviceGetUtilizationRates"),
                memory: function!("nvmlDeviceGetMemoryInfo_v2"),
                temperature: function!("nvmlDeviceGetTemperature"),
                power: function!("nvmlDeviceGetPowerUsage"),
                clock: optional!("nvmlDeviceGetClockInfo"),
                fan: optional!("nvmlDeviceGetFanSpeed"),
                limit: optional!("nvmlDeviceGetEnforcedPowerLimit"),
            })
        }
    }

    fn read(&self) -> GpuSample {
        let (mut usage, mut celsius, mut milliwatts) = ([0; 2], 0, 0);
        let (mut mhz, mut fan, mut limit) = (0, 0, 0);
        let mut memory = [NVML_MEMORY_V2, 0, 0, 0, 0];
        unsafe {
            GpuSample {
                name: self.name.clone(),
                usage: ((self.usage)(self.device, &mut usage) == 0).then_some(usage[0] as f32),
                temperature: ((self.temperature)(self.device, 0, &mut celsius) == 0)
                    .then_some(celsius as f32),
                watts: ((self.power)(self.device, &mut milliwatts) == 0)
                    .then_some(milliwatts as f32 / 1000.0),
                watts_limit: self
                    .limit
                    .filter(|f| f(self.device, &mut limit) == 0)
                    .map(|_| limit as f32 / 1000.0),
                mhz: self.clock.filter(|f| f(self.device, 0, &mut mhz) == 0).map(|_| mhz as f32),
                fan: self.fan.filter(|f| f(self.device, &mut fan) == 0).map(|_| fan as f32),
                // A ordem na estrutura é versão, total, reservado, livre, usado.
                vram: ((self.memory)(self.device, &mut memory) == 0)
                    .then_some((memory[4], memory[1])),
            }
        }
    }
}

/// "AMD Ryzen 7 5700X 8-Core Processor" vira "Ryzen 7 5700X".
fn short_name(full: &str) -> String {
    let full = full.replace("(R)", "").replace("(TM)", "");
    full.split_whitespace()
        .take_while(|w| !matches!(*w, "@" | "with"))
        .filter(|w| !matches!(*w, "AMD" | "Intel" | "NVIDIA" | "GeForce" | "CPU" | "Processor"))
        .filter(|w| !w.ends_with("-Core"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[allow(unused_unsafe)]
fn cpu_name() -> String {
    let mut text = Vec::new();
    for leaf in 0x8000_0002..=0x8000_0004u32 {
        let r = unsafe { std::arch::x86_64::__cpuid(leaf) };
        for part in [r.eax, r.ebx, r.ecx, r.edx] {
            text.extend_from_slice(&part.to_le_bytes());
        }
    }
    text.retain(|&b| b != 0);
    short_name(&String::from_utf8_lossy(&text))
}

/// Junta os contadores de disco. O nome da instância é, por exemplo, "0 D:" ou "1 C: E:".
fn disks(
    idle: Vec<(String, f32)>,
    bytes: &[(String, f32)],
    fixed: impl Fn(char) -> bool,
) -> Vec<Disk> {
    let mut list: Vec<Disk> = idle
        .into_iter()
        .filter_map(|(name, idle)| {
            let mut letters = name.split(' ').filter_map(|w| w.strip_suffix(':')?.chars().next());
            Some(Disk {
                letter: letters.find(|&l| fixed(l))?,
                busy: (100.0 - idle).clamp(0.0, 100.0),
                bytes_per_sec: bytes.iter().find(|(n, _)| *n == name).map_or(0.0, |(_, v)| *v),
                space: None,
            })
        })
        .collect();
    list.sort_by_key(|d| d.letter);
    list
}

/// Recebido e enviado pela conexão escolhida ou, sem escolha, pela mais ativa no momento.
/// Somar todas contaria duas vezes o tráfego que passa por VPN.
fn busiest_network(
    received: Vec<(String, f32)>,
    sent: &[(String, f32)],
    wanted: &str,
) -> Option<(f32, f32)> {
    let wanted = wanted.to_lowercase();
    received
        .into_iter()
        .filter(|(name, _)| name.to_lowercase().contains(&wanted))
        .map(|(name, rx)| (rx, sent.iter().find(|(n, _)| *n == name).map_or(0.0, |(_, v)| *v)))
        .max_by(|a, b| (a.0 + a.1).total_cmp(&(b.0 + b.1)))
}

pub struct Metrics {
    pub cpu_name: String,
    counters: Option<Counters>,
    nvml: Option<Nvml>,
}

impl Metrics {
    pub fn open() -> Self {
        let metrics =
            Metrics { cpu_name: cpu_name(), counters: Counters::open(), nvml: Nvml::open() };
        // Uso e velocidade são diferenças entre duas leituras: esta é a primeira.
        if let Some(c) = &metrics.counters {
            unsafe { PdhCollectQueryData(c.query) };
        }
        metrics
    }

    /// `network` é parte do nome da conexão a mostrar. Vazio escolhe a mais ativa.
    pub fn read(&self, network: &str) -> Sample {
        let mut sample = Sample { gpu: self.nvml.as_ref().map(Nvml::read), ..Default::default() };

        let mut memory: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        memory.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
        if unsafe { GlobalMemoryStatusEx(&mut memory) } != 0 {
            sample.ram = Some((memory.ullTotalPhys - memory.ullAvailPhys, memory.ullTotalPhys));
        }

        let Some(c) = &self.counters else { return sample };
        if unsafe { PdhCollectQueryData(c.query) } != 0 {
            return sample;
        }
        let cores = c.cpu.values();
        let percent = |v: f32| v.clamp(0.0, 100.0);
        sample.cpu = cores.iter().find(|(n, _)| n == "_Total").map(|(_, v)| percent(*v));
        let mut numbered: Vec<((u32, u32), f32)> =
            cores.iter().filter_map(|(n, v)| Some((core_number(n)?, percent(*v)))).collect();
        numbered.sort_by_key(|(n, _)| *n);
        sample.cores = numbered.into_iter().map(|(_, v)| v).collect();
        sample.cpu_mhz =
            c.cpu_base_mhz.total().zip(c.cpu_boost.total()).map(|(base, boost)| base * boost / 100.0);
        let root = |letter: char| wide(&format!("{letter}:\\"));
        sample.disks = disks(c.disk_idle.values(), &c.disk_bytes.values(), |letter| unsafe {
            GetDriveTypeW(root(letter).as_ptr()) == DRIVE_FIXED
        });
        for disk in &mut sample.disks {
            let (mut free, mut total) = (0, 0);
            let path = root(disk.letter);
            let ok = unsafe { GetDiskFreeSpaceExW(path.as_ptr(), &mut free, &mut total, null_mut()) };
            disk.space = (ok != 0).then_some((free, total));
        }
        let received = c.received.values();
        sample.net_names = received.iter().map(|(name, _)| name.clone()).collect();
        sample.net = busiest_network(received, &c.sent.values(), network);
        sample
    }
}

/// "0,12" é o núcleo 12 do primeiro processador. "0,_Total" e "_Total" são somas.
fn core_number(name: &str) -> Option<(u32, u32)> {
    let (group, core) = name.split_once(',')?;
    Some((group.parse().ok()?, core.parse().ok()?))
}

#[derive(Clone, Copy)]
pub struct Clock {
    pub local: SYSTEMTIME,
    /// Segundos desde 1970, no horário universal.
    pub unix: f64,
    pub uptime_secs: u64,
}

pub fn clock() -> Clock {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    unsafe {
        let mut local = std::mem::zeroed();
        GetLocalTime(&mut local);
        let unix = since.map_or(0.0, |d| d.as_secs_f64());
        Clock { local, unix, uptime_secs: GetTickCount64() / 1000 }
    }
}

impl Clock {
    pub fn minute_of_day(&self) -> u32 {
        u32::from(self.local.wHour) * 60 + u32::from(self.local.wMinute)
    }

    /// O mesmo dia, em outra hora.
    pub fn at_minute(mut self, minute: u32) -> Clock {
        self.unix += (f64::from(minute) - f64::from(self.minute_of_day())) * 60.0;
        self.local.wHour = (minute / 60 % 24) as u16;
        self.local.wMinute = (minute % 60) as u16;
        self
    }

    /// Hora e minuto locais de um momento próximo deste.
    pub fn local_time(&self, unix: f64) -> String {
        let seconds = f64::from(self.minute_of_day()) * 60.0 + f64::from(self.local.wSecond);
        let minute = ((seconds + unix - self.unix).rem_euclid(86_400.0) / 60.0) as u32;
        format!("{:02}:{:02}", minute / 60, minute % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list(items: &[(&str, f32)]) -> Vec<(String, f32)> {
        items.iter().map(|(n, v)| (n.to_string(), *v)).collect()
    }

    #[test]
    fn encurta_nomes() {
        assert_eq!(short_name("AMD Ryzen 7 5700X 8-Core Processor  "), "Ryzen 7 5700X");
        assert_eq!(short_name("NVIDIA GeForce RTX 5060"), "RTX 5060");
        assert_eq!(short_name("Intel(R) Core(TM) i5-10400 CPU @ 2.90GHz"), "Core i5-10400");
    }

    #[test]
    fn disco_travado_aparece_como_100() {
        // Caso real, de um SSD com mau contato no cabo: 0% livre e nada transferido.
        let idle = list(&[("0 D:", 0.0), ("2 C:", 88.0), ("4 F:", 99.0), ("_Total", 77.0)]);
        let bytes = list(&[("0 D:", 0.0), ("2 C:", 5.0)]);
        assert_eq!(
            disks(idle, &bytes, |l| l != 'F'),
            [
                Disk { letter: 'C', busy: 12.0, bytes_per_sec: 5.0, space: None },
                Disk { letter: 'D', busy: 100.0, bytes_per_sec: 0.0, space: None },
            ]
        );
    }

    #[test]
    fn hora_simulada_fica_no_mesmo_dia() {
        let now = clock();
        let later = now.at_minute(20 * 60 + 5);
        assert_eq!((later.local.wHour, later.local.wMinute, later.local.wDay), (20, 5, now.local.wDay));
        assert_eq!(later.local_time(later.unix + 3600.0), "21:05");
        assert_eq!(core_number("0,12"), Some((0, 12)));
        assert_eq!(core_number("0,_Total"), None);
    }

    #[test]
    fn rede_usa_a_conexao_mais_ativa_ou_a_escolhida() {
        let rx = list(&[("Realtek PCIe GbE", 100.0), ("VPN", 90.0)]);
        let tx = list(&[("Realtek PCIe GbE", 10.0), ("VPN", 9.0)]);
        assert_eq!(busiest_network(rx.clone(), &tx, ""), Some((100.0, 10.0)));
        assert_eq!(busiest_network(rx.clone(), &tx, "vpn"), Some((90.0, 9.0)));
        assert_eq!(busiest_network(rx, &tx, "wi-fi"), None);
    }

    /// Lê o PC de verdade: valores têm que existir e estar dentro do possível.
    #[test]
    fn leituras_reais_fazem_sentido() {
        let metrics = Metrics::open();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let s = metrics.read("");
        let (used, total) = s.ram.unwrap();
        assert!(used > 0 && used < total);
        assert!((0.0..=100.0).contains(&s.cpu.unwrap()));
        assert!((400.0..7000.0).contains(&s.cpu_mhz.unwrap()), "{:?}", s.cpu_mhz);
        assert!(!s.cores.is_empty() && s.cores.iter().all(|v| (0.0..=100.0).contains(v)));
        let c = s.disks.iter().find(|d| d.letter == 'C').unwrap();
        assert!(c.space.is_some_and(|(free, total)| free < total), "{c:?}");
        assert!(s.net.is_some());
    }
}
