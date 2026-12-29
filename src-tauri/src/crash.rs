use serde::Serialize;

/// What went wrong and what to do, only for causes documented by Microsoft (NTSTATUS/DXGI codes)
/// or a line the port printed itself. Anything else gets no guess.
#[derive(Serialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Advice {
    pub problem: String,
    pub action: String,
}

fn advice(problem: &str, action: &str) -> Advice {
    Advice { problem: problem.into(), action: action.into() }
}

const RUNTIMES: &str = "Na página do port, use Instalar runtimes (inclui o Visual C++ da Microsoft quando o port pede).";
const REPAIR: &str = "Use Versões e instale de novo a mesma versão, ou outra versão.";
const DRIVER: &str = "Atualize o driver da placa de vídeo pelo site do fabricante e baixe a qualidade gráfica.";
const MEMORY: &str = "Feche outros programas e deixe o Windows gerenciar o arquivo de paginação (Configurações avançadas do sistema > Desempenho).";

// Lines are lowercased before matching; the first match wins.
const LINES: &[(&[&str], &str, &str)] = &[
    (&["d3d12core.dll"], "O D3D12 Agility SDK (D3D12Core.dll) não foi achado ou é antigo.", RUNTIMES),
    (&["vcruntime140", "msvcp140"], "Falta o Visual C++ da Microsoft (vcruntime140/msvcp140).", RUNTIMES),
    (&["nvngx_dlss"], "O NVIDIA DLSS (nvngx_dlss.dll) não foi achado.", RUNTIMES),
    (&["sdl3.dll"], "O SDL3 (SDL3.dll) não foi achado.", RUNTIMES),
    (&["dxgi_error_device_removed", "dxgi_error_device_hung", "device removed", "device hung"], "A placa de vídeo parou de responder e o Windows reiniciou o driver.", DRIVER),
    (&["out of memory", "e_outofmemory", "outofmemory"], "Faltou memória (RAM ou de vídeo).", MEMORY),
    (&["game_scarlett_master.exe"], "O port não achou ou não conseguiu abrir o game_scarlett_master.exe.", "Em Configurações, confira a pasta do jogo e os avisos dela."),
];

pub fn explain(code: Option<i32>, log_tail: &str) -> Option<Advice> {
    let lower = log_tail.to_ascii_lowercase();
    let failing = |l: &str| ["error", "erro", "fail", "not found", "missing", "could not", "cannot", "panic", "fatal"].iter().any(|w| l.contains(w));
    for line in lower.lines().rev().filter(|l| failing(l)) {
        if let Some((_, problem, action)) = LINES.iter().find(|(keys, _, _)| keys.iter().any(|k| line.contains(k))) {
            return Some(advice(problem, action));
        }
    }
    let found = match code? as u32 {
        0xC000_0135 => advice("Falta uma DLL que o port precisa (0xC0000135).", RUNTIMES),
        0xC000_007B => advice("Uma DLL do port é de outra arquitetura ou está estragada (0xC000007B).", REPAIR),
        0xC000_0139 => advice("Uma DLL é antiga demais para o port (0xC0000139).", RUNTIMES),
        0xC000_0142 => advice("Uma DLL falhou ao iniciar (0xC0000142).", RUNTIMES),
        0xC000_0005 => advice("O port travou por um erro de memória (0xC0000005).", REPAIR),
        0xC000_0409 => advice("O port encerrou por um erro interno (0xC0000409).", REPAIR),
        0xC000_00FD => advice("O port encerrou por estouro de pilha (0xC00000FD).", REPAIR),
        0xC000_0017 | 0xC000_012D => advice("Faltou memória (0xC0000017/0xC000012D).", MEMORY),
        0x887A_0005 | 0x887A_0006 | 0x887A_0007 => advice("A placa de vídeo parou de responder e o Windows reiniciou o driver.", DRIVER),
        _ => return None,
    };
    Some(found)
}

/// Exit code as Windows writes it (`0xC0000135`), or decimal for small codes.
pub fn code_text(code: i32) -> String {
    match code as u32 {
        c if c > 0xFFFF => format!("0x{c:08X}"),
        c => c.to_string(),
    }
}

/// Message for a port that could not even start.
pub fn spawn_error(e: &std::io::Error) -> String {
    match e.raw_os_error() {
        Some(2) | Some(3) => "O executável do port não foi encontrado (o antivírus pode ter apagado). Repare o port em Versões.".into(),
        Some(5) => "O Windows negou abrir o port (antivírus ou permissão). Libere a pasta do port no antivírus.".into(),
        Some(193) | Some(216) => "O executável do port está estragado ou incompleto. Repare o port em Versões.".into(),
        Some(740) => "O port pede para abrir como administrador. Abra o launcher como administrador.".into(),
        Some(225) => "O Windows Defender bloqueou o port como ameaça. Veja o Histórico de proteção do Defender.".into(),
        _ => format!("Não foi possível abrir o port: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_codes_and_lines_become_advice() {
        let dll = explain(Some(0xC000_0135u32 as i32), "").unwrap();
        assert!(dll.problem.contains("0xC0000135") && dll.action.contains("Instalar runtimes"));
        let line = explain(Some(1), "starting\n[error] failed to load D3D12Core.dll from .\\\nbye").unwrap();
        assert!(line.problem.contains("Agility"));
        assert!(explain(Some(1), "loading D3D12Core.dll ok").is_none(), "a line without failure words is not a cause");
        assert!(explain(Some(1), "").is_none(), "an unknown failure gets no guess");
        assert!(explain(None, "").is_none());
        assert_eq!(code_text(0xC000_0135u32 as i32), "0xC0000135");
        assert_eq!(code_text(1), "1");
        let e = std::io::Error::from_raw_os_error(216);
        assert!(spawn_error(&e).contains("estragado"));
    }
}
