# Vortex Hub

Launcher de jogos para Windows, escrito em Rust nativo (egui + wgpu, sem WebView).
Junta num lugar só os jogos instalados da Steam, Epic, Ubisoft Connect, EA App, Xbox,
Riot, Rockstar, Minecraft (Launcher, CurseForge, Modrinth), Hydra e pastas suas.

## O que faz

- Acha os jogos instalados lendo os dados dos próprios launchers, sem pedir senha.
- Mostra também os jogos da sua conta Steam e Epic que não estão no PC.
- Abre cada jogo pelo caminho oficial da plataforma quando ela exige (Steam, Epic, Ubisoft...).
- Conta tempo de jogo, sessões e mostra a semana na tela de início.
- Acompanha downloads da Steam e da Epic com velocidade, tempo restante e gráfico.
- Três visuais: **Novo**, **Antigo** e **Mesclado** (Configurações → Aparência → Visual).
- Lembra tamanho e posição da janela.

## Segurança

- Não pede nem guarda senhas das plataformas.
- Não altera instalações de jogos.
- Valida executáveis, caminhos e argumentos antes de abrir um jogo.
- Não precisa de administrador.
- Não contorna DRM nem autenticação.

## Compilar

Requer Rust estável (edição 2024) no Windows.

```powershell
cargo build --release
```

O executável fica em `target\release\vortex-hub.exe`.
Para instalar só para o seu usuário, com atalhos na área de trabalho e no menu Iniciar:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\instalador\instalar.ps1
```

Os dados ficam em `%APPDATA%\Vortex Hub` (a mesma pasta da versão 1).

## Testes

```powershell
cargo test
```

Telas de conferência (modo de desenvolvimento), sobre uma cópia dos dados:

```powershell
$env:VORTEX_DATA_DIR = 'C:\caminho\copia'; $env:VORTEX_SHOTS = 'C:\caminho\imagens'; $env:VORTEX_LOOK = 'mixed'; cargo run
```

## Licenças

Fonte Bricolage Grotesque: SIL Open Font License (`assets/bricolage-LICENSE.txt`).
