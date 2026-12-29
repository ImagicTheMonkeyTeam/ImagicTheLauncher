use crate::i18n;
use serde::Serialize;

use crate::portwatch::Vendor;

#[derive(Serialize, Clone, Debug, Default)]
#[serde(rename_all = "camelCase")]
pub struct System {
    pub gpu: Option<String>,
    pub vendor: Option<Vendor>,
    pub vram_gb: Option<f64>,
    pub ram_gb: Option<f64>,
    pub cpu: Option<String>,
}

pub fn vendor_of(name: &str, vendor_id: u32) -> Vendor {
    let n = name.to_ascii_uppercase();
    match vendor_id {
        0x10DE => Vendor::Nvidia,
        0x1002 | 0x1022 => Vendor::Amd,
        0x8086 => Vendor::Intel,
        _ if n.contains("NVIDIA") => Vendor::Nvidia,
        _ if n.contains("AMD") || n.contains("RADEON") => Vendor::Amd,
        _ if n.contains("INTEL") => Vendor::Intel,
        _ => Vendor::Unknown,
    }
}

const GB: f64 = 1024.0 * 1024.0 * 1024.0;

// DXGI lists only adapters present now (the registry keeps removed cards); the one with the most
// dedicated memory wins, so a hybrid laptop reports its discrete GPU whenever it is awake.
#[cfg(windows)]
pub fn detect() -> System {
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    let mut system = System::default();
    unsafe {
        if let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() {
            let mut best: Option<(String, u32, usize)> = None;
            let mut i = 0;
            while let Ok(adapter) = factory.EnumAdapters1(i) {
                i += 1;
                let Ok(desc) = adapter.GetDesc1() else { continue };
                if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                    continue;
                }
                let len = desc.Description.iter().position(|c| *c == 0).unwrap_or(desc.Description.len());
                let name = String::from_utf16_lossy(&desc.Description[..len]);
                if best.as_ref().is_none_or(|b| desc.DedicatedVideoMemory > b.2) {
                    best = Some((name, desc.VendorId, desc.DedicatedVideoMemory));
                }
            }
            if let Some((name, id, vram)) = best {
                system.vendor = Some(vendor_of(&name, id));
                system.vram_gb = Some(vram as f64 / GB);
                system.gpu = Some(name);
            }
        }
        let mut memory = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
        if GlobalMemoryStatusEx(&mut memory).is_ok() {
            system.ram_gb = Some(memory.ullTotalPhys as f64 / GB);
        }
    }
    system.cpu = cpu_name();
    system
}

#[cfg(windows)]
fn cpu_name() -> Option<String> {
    reg_string(windows::core::w!("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0"), windows::core::w!("ProcessorNameString"))
}

/// "Windows 10 Pro 24H2 (build 26200)" from the registry; the support summary uses it.
#[cfg(windows)]
pub fn windows_name() -> Option<String> {
    use windows::core::w;
    let key = w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion");
    let name = reg_string(key, w!("ProductName"))?;
    let release = reg_string(key, w!("DisplayVersion")).unwrap_or_default();
    let build = reg_string(key, w!("CurrentBuild")).unwrap_or_default();
    Some(format!("{} {release} (build {build})", product(&name, &build)))
}

/// Windows 11 still says "Windows 10" in ProductName; the build number tells them apart.
fn product(name: &str, build: &str) -> String {
    match build.parse::<u32>() {
        Ok(b) if b >= 22000 => name.replacen("Windows 10", "Windows 11", 1),
        _ => name.to_string(),
    }
}

#[cfg(not(windows))]
pub fn windows_name() -> Option<String> {
    None
}

#[cfg(windows)]
fn reg_string(key: windows::core::PCWSTR, value: windows::core::PCWSTR) -> Option<String> {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let mut buf = [0u16; 256];
    let mut len = (buf.len() * 2) as u32;
    let status = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, value, RRF_RT_REG_SZ, None, Some(buf.as_mut_ptr().cast()), Some(&mut len)) };
    status.is_ok().then_some(())?;
    let end = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..end]).trim().to_string()).filter(|s| !s.is_empty())
}

#[cfg(not(windows))]
pub fn detect() -> System {
    System::default()
}

/// What "Checar meu PC" reads. Read only: nothing is written, the registry included.
#[derive(Clone, Debug, Default)]
pub struct PcFacts {
    pub windows: Option<String>,
    pub build: Option<u32>,
    pub gpu: Option<String>,
    pub vendor: Option<Vendor>,
    pub driver: Option<[u16; 4]>,
    /// Highest D3D12 feature level the card accepts, as (major, minor); `None` = no D3D12 at all.
    pub feature_level: Option<(u32, u32)>,
    /// GPU upload heaps, which D3D12 only reports with Resizable BAR on; `None` = this Windows or driver does not say.
    pub rebar: Option<bool>,
    pub tdr_delay: Option<u32>,
    pub tdr_level: Option<u32>,
    /// `HwSchMode`: 2 = hardware GPU scheduling on, 1 = off; `None` = never set.
    pub hags: Option<u32>,
    pub memory: Option<Memory>,
    pub game_disk: Option<Disk>,
    pub system_disk: Option<Disk>,
    /// Most RAM one of the ports (the installed ones, else all of our list) asks for, per PortWatch.
    pub need: Option<(f64, String)>,
    /// Size of the largest port package installed.
    pub package: Option<u64>,
}

/// Bytes. `commit` is what Windows can promise to programs: RAM plus page file.
#[derive(Clone, Copy, Debug, Default)]
pub struct Memory {
    pub ram: u64,
    pub ram_free: u64,
    pub commit: u64,
    pub commit_free: u64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Disk {
    pub letter: char,
    /// Has a seek penalty: a spinning disk. `None` = the drive does not say.
    pub hdd: Option<bool>,
    pub free: Option<u64>,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Warn,
    Bad,
    Info,
}

#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Check {
    pub label: String,
    pub value: String,
    pub status: Status,
    pub help: String,
}

/// NVIDIA's own number comes from the last five digits of the Windows driver version (32.0.15.9144 is 591.44).
pub fn driver_text(v: [u16; 4], vendor: Option<Vendor>) -> String {
    let windows = format!("{}.{}.{}.{}", v[0], v[1], v[2], v[3]);
    if vendor != Some(Vendor::Nvidia) {
        return windows;
    }
    let n = (v[2] as u32 % 10) * 10000 + v[3] as u32;
    format!("{}.{:02} ({windows})", n / 100, n % 100)
}

const TDR_KEY: &str = "HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\GraphicsDrivers";

pub fn checks(f: &PcFacts) -> Vec<Check> {
    let check = |label, value: String, status, help: &str| Check { label: i18n::text(label), value, status, help: i18n::text(help) };
    let mut out = vec![];
    out.push(match f.build {
        Some(b) if b < 18363 => check("Windows", f.windows.clone().unwrap_or_default(), Status::Bad, /* t */ "O D3D12 Agility SDK que os ports usam pede o Windows 10 1909 ou mais novo. Atualize o Windows pelo Windows Update."),
        Some(b) if b < 22000 => check("Windows", f.windows.clone().unwrap_or_default(), Status::Warn, /* t */ "No Windows 10 o port precisa do D3D12Core.dll (Agility SDK) na pasta dele. Use Instalar runtimes na página do port."),
        Some(_) => check("Windows", f.windows.clone().unwrap_or_default(), Status::Ok, /* t */ "Windows 11: o D3D12 do sistema já atende os ports."),
        None => check("Windows", tr!("Não identificado"), Status::Info, ""),
    });
    out.push(match f.feature_level {
        Some((12, minor)) => check("D3D12", tr!("nível 12_{minor}", minor = minor), Status::Ok, /* t */ "A placa atende o nível 12_0 que os ports pedem."),
        Some((major, minor)) => check("D3D12", tr!("nível {major}_{minor}", major = major, minor = minor), Status::Bad, /* t */ "Os ports pedem D3D12 nível 12_0. Esta placa ou o driver dela não chega lá: atualize o driver; se não resolver, a placa é antiga demais."),
        None => check("D3D12", tr!("indisponível"), Status::Bad, /* t */ "O Windows não conseguiu abrir o D3D12 nesta placa. Instale o driver do fabricante (NVIDIA, AMD ou Intel), não o genérico da Microsoft."),
    });
    out.push(match f.rebar {
        Some(true) => check("Resizable BAR", tr!("ligado"), Status::Ok, /* t */ "A placa enxerga a memória de vídeo inteira; ajuda no carregamento."),
        Some(false) => check("Resizable BAR", tr!("não confirmado"), Status::Warn, /* t */ "O driver não informa o heap de upload que só existe com Resizable BAR ligado. Se a placa e a placa-mãe têm suporte, ligue Resizable BAR (Smart Access Memory na AMD) no BIOS."),
        None => check("Resizable BAR", tr!("não deu para conferir"), Status::Info, /* t */ "Este Windows ou este driver não informa. A conferência pede Windows 11 24H2 e driver recente."),
    });
    let delay = f.tdr_delay.unwrap_or(2);
    out.push(match f.tdr_level {
        Some(0) => check("TDR", "desligado (TdrLevel = 0)".into(), Status::Warn, /* t */ "Com a detecção de travamento desligada, um travamento da placa congela o PC inteiro em vez de reiniciar só o driver. Para voltar ao padrão, apague o valor TdrLevel em HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\GraphicsDrivers."),
        _ => check(
            "TDR",
            format!("{delay} s{}", if f.tdr_delay.is_none() { tr!(" (padrão do Windows)") } else { String::new() }),
            Status::Info,
            &tr!("Tempo que o Windows espera a placa antes de reiniciar o driver. Se o jogo fecha com \"placa reiniciada\" (DXGI_ERROR_DEVICE_REMOVED) em cenas pesadas, você pode aumentar TdrDelay (DWORD, em segundos) em {key}. O launcher não mexe no registro.", key = TDR_KEY),
        ),
    });
    out.push(match (f.driver, &f.gpu) {
        (Some(v), Some(gpu)) => check(/* t */ "Driver de vídeo", format!("{gpu} · {}", driver_text(v, f.vendor)), Status::Info, /* t */ "Driver antigo é a causa mais comum de falha ao abrir. Atualize pelo app ou site do fabricante da placa."),
        _ => check(/* t */ "Driver de vídeo", tr!("não identificado"), Status::Info, /* t */ "Instale o driver do fabricante da placa."),
    });
    out.push(check(
        /* t */ "Agendamento de GPU por hardware",
        i18n::text(match f.hags {
            Some(2) => /* t */ "ligado",
            Some(1) => /* t */ "desligado",
            _ => /* t */ "padrão do driver",
        }),
        Status::Info,
        /* t */ "Só informação. Para mudar: Configurações do Windows > Sistema > Tela > Gráficos; depois reinicie o PC.",
    ));
    if let Some(m) = f.memory {
        out.extend(memory_checks(m, f.need.as_ref()));
    }
    out.extend(disk_checks(f));
    out
}

fn gb(bytes: u64) -> String {
    i18n::decimal(format!("{:.1} GB", bytes as f64 / GB))
}

const PAGEFILE: &str = /* t */ "Em Configurações avançadas do sistema > Desempenho > Avançado > Memória virtual, deixe o Windows gerenciar o arquivo de paginação e reinicie.";

fn memory_checks(m: Memory, need: Option<&(f64, String)>) -> [Check; 2] {
    let check = |label, value: String, status, help: String| Check { label: i18n::text(label), value, status, help };
    let pagefile = m.commit.saturating_sub(m.ram);
    let value = tr!("{total} ({ram} de RAM + {pagefile} de paginação)", total = gb(m.commit), ram = gb(m.ram), pagefile = gb(pagefile));
    // Windows shows 16 GB as 15.9: the whole number the person knows is the one compared.
    let short = need.filter(|(need, _)| (m.commit as f64 / GB).round() < *need);
    let total = if pagefile < 1 << 30 {
        check(/* t */ "Memória total", value, Status::Warn, tr!("O arquivo de paginação está desligado ou quase: quando a RAM acaba, o jogo fecha. {pagefile}", pagefile = i18n::text(PAGEFILE)))
    } else if let Some((need, port)) = short {
        check(/* t */ "Memória total", value, Status::Warn, tr!("Pouca para o {port}, que pede {need} GB de RAM. {pagefile} Se o Windows já gerencia, ele cresce até onde o disco do sistema deixar: libere espaço nele.", port = port, need = need, pagefile = i18n::text(PAGEFILE)))
    } else {
        let help = need.map_or_else(|| tr!("Sem o número do PortWatch agora, não há com o que comparar."), |(need, port)| tr!("Cobre os {need} GB de RAM que o {port} pede.", need = need, port = port));
        check(/* t */ "Memória total", value, Status::Ok, help)
    };
    let free = check(
        /* t */ "Memória livre agora",
        tr!("{ram} de RAM; {total} contando a paginação", ram = gb(m.ram_free), total = gb(m.commit_free)),
        Status::Info,
        tr!("Antes de jogar, feche navegador e outros programas pesados."),
    );
    [total, free]
}

fn disk_checks(f: &PcFacts) -> Vec<Check> {
    let mut out = vec![];
    let check = |label, value: String, status, help: String| Check { label: i18n::text(label), value, status, help };
    if let Some(d) = &f.game_disk {
        out.push(match d.hdd {
            Some(true) => check(/* t */ "Disco do jogo", tr!("{disk}: é um HD", disk = d.letter), Status::Warn, tr!("Em HD o jogo carrega devagar e engasga. Mova a pasta do jogo para um SSD e escolha a nova pasta em Configurações.")),
            Some(false) => check(/* t */ "Disco do jogo", tr!("{disk}: é um SSD", disk = d.letter), Status::Ok, String::new()),
            None => check(/* t */ "Disco do jogo", tr!("{disk}: o Windows não informa o tipo", disk = d.letter), Status::Info, String::new()),
        });
        if let Some(free) = d.free {
            // An update holds the downloaded package and the new files beside the version kept: twice the package at least.
            let short = f.package.filter(|p| free < p.saturating_mul(2));
            out.push(match short {
                Some(p) => check(/* t */ "Espaço no disco do jogo", tr!("{free} livres em {disk}:", free = gb(free), disk = d.letter), Status::Warn, tr!("Atualizar o maior port instalado precisa de pelo menos {size}. Libere espaço em Configurações do Windows > Sistema > Armazenamento.", size = gb(p.saturating_mul(2)))),
                None => check(/* t */ "Espaço no disco do jogo", tr!("{free} livres em {disk}:", free = gb(free), disk = d.letter), Status::Info, tr!("Para liberar: Configurações do Windows > Sistema > Armazenamento.")),
            });
        }
    }
    if let Some(Disk { letter, free: Some(free), .. }) = &f.system_disk {
        if f.game_disk.as_ref().is_none_or(|g| g.letter != *letter) {
            out.push(check(/* t */ "Espaço no disco do sistema", tr!("{free} livres em {disk}:", free = gb(*free), disk = letter), Status::Info, tr!("É onde o arquivo de paginação cresce. Para liberar: Configurações do Windows > Sistema > Armazenamento.")));
        }
    }
    out
}

/// Drive letter of a path ("E:\\Jogos" is E); network and other paths have none.
fn drive_of(path: &std::path::Path) -> Option<char> {
    let text = path.to_str()?;
    let mut chars = text.chars();
    let letter = chars.next()?.to_ascii_uppercase();
    (letter.is_ascii_alphabetic() && chars.next() == Some(':')).then_some(letter)
}

/// Memory and the disks of the game and of Windows. Read only: the drive is opened with no access
/// rights, which is enough to ask what it is and needs no administrator.
#[cfg(windows)]
pub fn resources(f: &mut PcFacts, game_dir: Option<&std::path::Path>) {
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut memory = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut memory) }.is_ok() {
        f.memory = Some(Memory { ram: memory.ullTotalPhys, ram_free: memory.ullAvailPhys, commit: memory.ullTotalPageFile, commit_free: memory.ullAvailPageFile });
    }
    f.game_disk = game_dir.and_then(drive_of).map(disk);
    f.system_disk = std::env::var_os("SystemDrive").and_then(|d| drive_of(std::path::Path::new(&d))).map(disk);
}

#[cfg(windows)]
fn disk(letter: char) -> Disk {
    use windows::core::HSTRING;
    use windows::Win32::Foundation::CloseHandle;
    use windows::Win32::Storage::FileSystem::{CreateFileW, GetDiskFreeSpaceExW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
    use windows::Win32::System::Ioctl::{PropertyStandardQuery, StorageDeviceSeekPenaltyProperty, DEVICE_SEEK_PENALTY_DESCRIPTOR, IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_PROPERTY_QUERY};
    use windows::Win32::System::IO::DeviceIoControl;
    let mut disk = Disk { letter, hdd: None, free: None };
    unsafe {
        let mut free = 0u64;
        if GetDiskFreeSpaceExW(&HSTRING::from(format!("{letter}:\\")), Some(&mut free), None, None).is_ok() {
            disk.free = Some(free);
        }
        let volume = HSTRING::from(format!("\\\\.\\{letter}:"));
        let Ok(handle) = CreateFileW(&volume, 0, FILE_SHARE_READ | FILE_SHARE_WRITE, None, OPEN_EXISTING, FILE_FLAGS_AND_ATTRIBUTES(0), None) else { return disk };
        let query = STORAGE_PROPERTY_QUERY { PropertyId: StorageDeviceSeekPenaltyProperty, QueryType: PropertyStandardQuery, ..Default::default() };
        let mut answer = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
        let mut got = 0u32;
        let asked = DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some((&query as *const STORAGE_PROPERTY_QUERY).cast()),
            std::mem::size_of_val(&query) as u32,
            Some((&mut answer as *mut DEVICE_SEEK_PENALTY_DESCRIPTOR).cast()),
            std::mem::size_of_val(&answer) as u32,
            Some(&mut got),
            None,
        );
        if asked.is_ok() && got as usize >= std::mem::size_of_val(&answer) {
            disk.hdd = Some(answer.IncursSeekPenalty != 0);
        }
        let _ = CloseHandle(handle);
    }
    disk
}

#[cfg(not(windows))]
pub fn resources(_: &mut PcFacts, _: Option<&std::path::Path>) {}

#[cfg(windows)]
fn reg_dword(key: windows::core::PCWSTR, value: windows::core::PCWSTR) -> Option<u32> {
    use windows::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_DWORD};
    let mut data = 0u32;
    let mut len = 4u32;
    let status = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, key, value, RRF_RT_REG_DWORD, None, Some((&mut data as *mut u32).cast()), Some(&mut len)) };
    status.is_ok().then_some(data)
}

#[cfg(windows)]
pub fn facts() -> PcFacts {
    use windows::core::{w, Interface};
    use windows::Win32::Graphics::Direct3D::*;
    use windows::Win32::Graphics::Direct3D12::{D3D12CreateDevice, ID3D12Device, D3D12_FEATURE_D3D12_OPTIONS16, D3D12_FEATURE_DATA_D3D12_OPTIONS16};
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIAdapter1, IDXGIDevice, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};

    let mut f = PcFacts {
        windows: windows_name(),
        build: reg_string(w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"), w!("CurrentBuild")).and_then(|b| b.parse().ok()),
        tdr_delay: reg_dword(w!("SYSTEM\\CurrentControlSet\\Control\\GraphicsDrivers"), w!("TdrDelay")),
        tdr_level: reg_dword(w!("SYSTEM\\CurrentControlSet\\Control\\GraphicsDrivers"), w!("TdrLevel")),
        hags: reg_dword(w!("SYSTEM\\CurrentControlSet\\Control\\GraphicsDrivers"), w!("HwSchMode")),
        ..Default::default()
    };
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else { return f };
        let mut best: Option<(IDXGIAdapter1, String, u32, usize)> = None;
        let mut i = 0;
        while let Ok(adapter) = factory.EnumAdapters1(i) {
            i += 1;
            let Ok(desc) = adapter.GetDesc1() else { continue };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 || best.as_ref().is_some_and(|b| desc.DedicatedVideoMemory <= b.3) {
                continue;
            }
            let len = desc.Description.iter().position(|c| *c == 0).unwrap_or(desc.Description.len());
            best = Some((adapter, String::from_utf16_lossy(&desc.Description[..len]), desc.VendorId, desc.DedicatedVideoMemory));
        }
        let Some((adapter, name, vendor_id, _)) = best else { return f };
        f.vendor = Some(vendor_of(&name, vendor_id));
        f.gpu = Some(name);
        if let Ok(v) = adapter.CheckInterfaceSupport(&IDXGIDevice::IID) {
            f.driver = Some([(v >> 48) as u16, (v >> 32) as u16, (v >> 16) as u16, v as u16]);
        }
        // A null device pointer only asks whether the level is supported; nothing is created.
        let levels = [(D3D_FEATURE_LEVEL_12_2, (12, 2)), (D3D_FEATURE_LEVEL_12_1, (12, 1)), (D3D_FEATURE_LEVEL_12_0, (12, 0)), (D3D_FEATURE_LEVEL_11_1, (11, 1)), (D3D_FEATURE_LEVEL_11_0, (11, 0))];
        f.feature_level = levels.iter().find(|(l, _)| D3D12CreateDevice(&adapter, *l, std::ptr::null_mut::<Option<ID3D12Device>>()).is_ok()).map(|(_, v)| *v);
        let mut device: Option<ID3D12Device> = None;
        if f.feature_level.is_some() && D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_11_0, &mut device).is_ok() {
            if let Some(device) = device {
                let mut opts = D3D12_FEATURE_DATA_D3D12_OPTIONS16::default();
                let size = std::mem::size_of_val(&opts) as u32;
                if device.CheckFeatureSupport(D3D12_FEATURE_D3D12_OPTIONS16, (&mut opts as *mut D3D12_FEATURE_DATA_D3D12_OPTIONS16).cast(), size).is_ok() {
                    f.rebar = Some(opts.GPUUploadHeapSupported.as_bool());
                }
            }
        }
    }
    f
}

#[cfg(not(windows))]
pub fn facts() -> PcFacts {
    PcFacts::default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vendor_by_id_or_name() {
        assert_eq!(vendor_of("whatever", 0x10DE), Vendor::Nvidia);
        assert_eq!(vendor_of("AMD Radeon RX 7600", 0), Vendor::Amd);
        assert_eq!(vendor_of("Radeon(TM) Graphics", 0), Vendor::Amd);
        assert_eq!(vendor_of("Microsoft Basic Render Driver", 0x1414), Vendor::Unknown);
    }

    #[test]
    fn detect_does_not_panic() {
        let _ = detect();
        let mut f = facts();
        resources(&mut f, Some(&std::env::temp_dir()));
        assert!(f.memory.is_some_and(|m| m.commit >= m.ram / 2) && f.game_disk.as_ref().is_some_and(|d| d.free.is_some()));
        assert!(checks(&f).len() >= 9);
    }

    #[test]
    fn memory_and_disk_warnings_need_a_reference() {
        let g = 1u64 << 30;
        let base = PcFacts {
            memory: Some(Memory { ram: 16 * g - g / 8, ram_free: 8 * g, commit: 24 * g, commit_free: 12 * g }),
            game_disk: Some(Disk { letter: 'D', hdd: Some(false), free: Some(10 * g) }),
            system_disk: Some(Disk { letter: 'C', hdd: Some(false), free: Some(50 * g) }),
            need: Some((18.0, "VODKA".into())),
            package: Some(g),
            ..Default::default()
        };
        let by = |f: &PcFacts, label: &str| checks(f).into_iter().find(|c| c.label == label).unwrap();
        assert_eq!(by(&base, "Memória total").status, Status::Ok);
        assert_eq!(by(&base, "Disco do jogo").status, Status::Ok);
        assert_eq!(by(&base, "Espaço no disco do jogo").status, Status::Info);
        assert_eq!(by(&base, "Espaço no disco do sistema").value, "50,0 GB livres em C:");
        let small = PcFacts { memory: Some(Memory { commit: 17 * g, ..base.memory.unwrap() }), ..base.clone() };
        assert!(by(&small, "Memória total").help.starts_with("Pouca para o VODKA, que pede 18 GB"));
        let none = PcFacts { memory: Some(Memory { commit: 16 * g, ..base.memory.unwrap() }), need: None, ..base.clone() };
        assert!(by(&none, "Memória total").help.contains("desligado"));
        let full = PcFacts { game_disk: Some(Disk { letter: 'C', hdd: Some(true), free: Some(g) }), ..base };
        assert_eq!((by(&full, "Disco do jogo").status, by(&full, "Espaço no disco do jogo").status), (Status::Warn, Status::Warn));
        assert!(!checks(&full).iter().any(|c| c.label == "Espaço no disco do sistema"), "same disk, said once");
        assert_eq!(drive_of(std::path::Path::new("e:\\x")), Some('E'));
        assert_eq!(drive_of(std::path::Path::new("\\\\server\\x")), None);
    }

    #[test]
    fn windows_11_by_build() {
        assert_eq!(product("Windows 10 Pro", "26200"), "Windows 11 Pro");
        assert_eq!(product("Windows 10 Pro", "19045"), "Windows 10 Pro");
        assert_eq!(product("Windows 10 Pro", ""), "Windows 10 Pro");
    }

    #[test]
    fn driver_numbers() {
        assert_eq!(driver_text([32, 0, 15, 9144], Some(Vendor::Nvidia)), "591.44 (32.0.15.9144)");
        assert_eq!(driver_text([31, 0, 15, 6094], Some(Vendor::Nvidia)), "560.94 (31.0.15.6094)");
        assert_eq!(driver_text([31, 0, 24033, 1003], Some(Vendor::Amd)), "31.0.24033.1003");
    }

    #[test]
    fn checks_explain_each_fact() {
        let good = PcFacts {
            windows: Some("Windows 11 Pro".into()),
            build: Some(26200),
            gpu: Some("RTX 4070".into()),
            vendor: Some(Vendor::Nvidia),
            driver: Some([32, 0, 15, 9144]),
            feature_level: Some((12, 2)),
            rebar: Some(true),
            tdr_delay: None,
            tdr_level: None,
            ..Default::default()
        };
        let c = checks(&good);
        assert!(c[..3].iter().all(|x| x.status == Status::Ok), "{c:?}");
        assert_eq!(c[3].value, "2 s (padrão do Windows)");
        assert!(c[3].help.contains("não mexe no registro"));
        assert_eq!(c[4].value, "RTX 4070 · 591.44 (32.0.15.9144)");
        let old = PcFacts { build: Some(19045), feature_level: Some((11, 1)), rebar: Some(false), tdr_delay: Some(10), tdr_level: Some(0), ..good.clone() };
        let c = checks(&old);
        assert_eq!(c.iter().map(|x| x.status.clone()).collect::<Vec<_>>(), [Status::Warn, Status::Bad, Status::Warn, Status::Warn, Status::Info, Status::Info]);
        assert!(c[0].help.contains("D3D12Core.dll") && c[1].value == "nível 11_1");
        let none = checks(&PcFacts { build: Some(17763), ..Default::default() });
        assert_eq!((none[0].status.clone(), none[1].value.as_str(), none[2].status.clone()), (Status::Bad, "indisponível", Status::Info));
    }
}
