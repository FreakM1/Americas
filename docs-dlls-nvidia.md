# DLLs NVIDIA/AMD/Microsoft do clone VIctory-NVIDIA-novo: auditoria estática

Escopo: leitura de texto apenas. Nada foi baixado, executado ou compilado. Clone analisado:
`<workspace>\VIctory-NVIDIA-novo` (fork do VIctory/DexNom, GPL-3.0).
Os scripts foram tratados como dados. Não encontrei nenhuma instrução embutida dirigida a agentes.
Nada abaixo foi verificado contra a internet: URLs, tamanhos e tags vêm só do texto dos scripts.

## 1. Script por script

### 1.1 `scripts/get-nvidia-sdks.ps1` (chamado por `Get-NVIDIA-DLSS.cmd`, por `play-gta6-framegen.ps1` e embutido em `victory.exe` via `include_str!`)

- O que faz: baixa DLLs do NVIDIA Streamline (interposer, plugins, DLSS, DLSS-G) e as licenças.
- Origem:
  - `https://github.com/NVIDIA-RTX/Streamline/releases/download/v2.14.16/streamline-sdk-v2.14.16.zip`.
  - Domínio github.com (redireciona para um CDN do GitHub). É o repositório oficial da NVIDIA (org NVIDIA-RTX).
  - A tag é parâmetro (`-StreamlineTag`, padrão `v2.14.16`).
- Método:
  - Primeiro tenta extrair só os arquivos necessários do zip remoto, por HTTP Range (lê o diretório central do zip no fim do arquivo e pede cada entrada). Isso dá cerca de 70 MB.
  - Se falhar, baixa o zip inteiro (cerca de 263 MB, comentado no script) com `curl.exe` ou `Invoke-WebRequest`. Extrai com `Expand-Archive`, copia só as DLLs da lista e apaga o zip.
  - Arquivos pedidos: `sl.interposer.dll`, `sl.common.dll`, `sl.dlss.dll`, `sl.dlss_g.dll`, `sl.reflex.dll`, `sl.pcl.dll`, `nvngx_dlss.dll`, `nvngx_dlssg.dll`, mais `license.txt` e `*license*.txt`. Regex em `bin/x64/`, excluindo `development\` no caminho do zip completo.
- Verificação de hash: nenhuma. Confirmei no texto. Só checa que os arquivos existem e que o tamanho descompactado bate com o do cabeçalho do zip, o que é integridade de formato, não de origem. Não faz `Get-AuthenticodeSignature`.
- Verificação de assinatura: o script não faz. O app Rust faz depois, em `crates/victory-gpu/src/streamline.rs` (linhas ~786-812, `WinVerifyTrust`, usado para `sl.interposer.dll`). O `Streamline` verifica a assinatura NVIDIA dos plugins quando os carrega (segundo `docs/dlss.md`). Ou seja, a checagem acontece no momento em que a DLL é carregada, o oposto do que você quer (conferir antes de carregar).
- Onde grava: `<repo>\nvidia-sdk\Streamline\bin\x64`, ou a pasta de `-To` (o app usa `%LOCALAPPDATA%\victory\...` via `victory get-dlss`).
- Outros efeitos:
  - Não mexe em registro, não instala nada, não altera o jogo, não mexe em Defender/firewall.
  - Define TLS 1.2 e `$ProgressPreference`.
  - Cria e remove pastas temporárias em `nvidia-sdk`.
- Risco do wrapper: `Get-NVIDIA-DLSS.cmd` roda `powershell -NoProfile -ExecutionPolicy Bypass -File ...`. O Bypass vale só para esse processo e esse script (não altera a política da máquina). O app Rust (`apps/victory/src/play.rs`, linhas ~441, 504, 581, 698) também grava o script em disco, executa com `-ExecutionPolicy Bypass` e apaga em seguida. O `play.rs` ainda pode disparar o download automaticamente: se você escolher DLSS no menu F1, ele baixa sem perguntar (`offer_dlss(picked=true)`); fora disso pergunta `[Y/n]` com padrão Sim.

### 1.2 `scripts/get-amd-fsr.ps1` (chamado por `Get-AMD-FSR.cmd`)

- Origem: `https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/v2.4.0/Kits/FidelityFX/signedbin/<arquivo>`. É o repositório oficial da AMD (GPUOpen).
- Arquivos: `amd_fidelityfx_loader_dx12.dll` e `amd_fidelityfx_framegeneration_dx12.dll`, cerca de 30 MB no total. Também `docs/license.md`.
- Hash: sim, SHA-256 fixo no script para cada DLL.
  - loader: `E2191D3C0828BE45EB8AFFD4E3EC0378F2293ADC345B772A7170EDCF3B021ECB`.
  - framegeneration: `E6843252F58B0341A0D80F6A20BC0D840643EE95BC48C22CAC08745344577BB6`.
  - Em caso de divergência apaga o arquivo e dá erro.
- Esses hashes foram escolhidos pelo fork, não são hashes publicados pela AMD. Valem como "pin" do que o autor testou.
- Assinatura: o script não confere; o jogo exige assinatura válida da AMD ao carregar (comentário no cabeçalho do script).
- Grava em `amd-sdk\FidelityFX\bin` (ou `-To`). Sem registro, sem instalação.
- Relevância para nós: baixa prioridade, é só frame generation FSR 3 (rejeitado).

### 1.3 `scripts/get-d3d12.ps1`

- Origem: `https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.d3d12/1.614.1/microsoft.direct3d.d3d12.1.614.1.nupkg` (nuget.org, pacote oficial da Microsoft), cerca de 22 MB.
- Extrai `build/native/bin/x64/D3D12Core.dll` (D3D12 Agility SDK 1.614.1) e `LICENSE.txt`.
- Hashes:
  - pacote `9880AA91602DD51DD6CF7911A2BCA7A2323513B15338573CDE014B3356EEAFF2`.
  - DLL `8A23D826B25B4329522FF451CB52B7F2B34D7F2913CFEB878371CE8BD765FE2D`.
  - Em ambos, divergência apaga o arquivo e interrompe.
- Também executa `Get-AuthenticodeSignature` e exige `Valid` com assinante `CN=Microsoft Corporation`. É o único dos scripts de download com verificação em dupla camada.
- Grava em `target\release\D3D12\D3D12Core.dll`. Windows 10 precisa dele por causa de shaders SM 6.6; no Windows 11 recente pode não ser necessário. Não instala em sistema, só ao lado do `victory.exe`.
- Não é NVIDIA, mas é a DLL que o emulador pede para rodar.

### 1.4 `scripts/get-mfg-unlocker.ps1`

- Origem: `https://github.com/dashdogy/MFG-Unlocker/releases/download/v1.7.2/MFGUnlocker-v1.7.2.zip` (cerca de 5 MB). Este é terceiro, não NVIDIA, de um autor individual, e "não testado" pelo próprio fork.
- Faz: habilita DLSS Frame Generation em RTX 20/30 (que a NVIDIA não suporta). Isso não nos interessa (RTX 5060 Ti tem MFG nativo e o usuário rejeita FG).
- Hash: SHA-256 do zip `E002D624E3E7BA5CEDAB7211043C096FE8F555C30FF43500235A0686C7893F22` e da DLL `A9B1C01727FA72763BEF8F604E44EC165CE1C98272DE00719572B766A11CF28F`, ambos do `SHA256SUMS.txt` do mesmo autor (autenticação circular: o hash vem da mesma fonte do arquivo).
- Grava em `%LOCALAPPDATA%\victory\mfg-unlocker`. Só é carregado com `VICTORY_MFG_UNLOCKER=1`.
- Recomendação: NÃO baixar. É um mod de terceiro que se injeta no caminho do DLSS-G, sem assinatura NVIDIA, e sem utilidade para o nosso caso.

### 1.5 Outros scripts

- `.cmd`: `Get-NVIDIA-DLSS.cmd`, `Get-AMD-FSR.cmd`, `PLAY_FRAMEGEN.cmd`, `Play-VIctory.cmd` chamam PowerShell com `-NoProfile -ExecutionPolicy Bypass -File` (escopo de processo).
- `play-gta6-framegen.ps1`:
  - Lê (somente leitura) `HKLM:\SYSTEM\CurrentControlSet\Control\GraphicsDrivers\HwSchMode` para checar HAGS.
  - Faz backup de saves com `Copy-Item` para `D:\victory-save-backups` ou `%USERPROFILE%`.
  - Chama `get-nvidia-sdks.ps1` automaticamente se faltar o `sl.interposer.dll`.
  - Não altera registro.
- Em `scripts/*.ps1` (play, play-foxhound, play-nvidia, fullscreen) não achei `Set-ItemProperty`, `reg add`, `schtasks`, `Add-MpPreference`, `Invoke-Expression` nem downloads além dos listados.
- `docs/dlss.md` menciona que o usuário PODE criar `HKLM\SOFTWARE\NVIDIA Corporation\Global\NGXCore\DLSSG_IndicatorText` manualmente (indicador na tela); nenhum script faz isso.
- Não foi feita varredura completa dos ~320 arquivos Rust. Foram lidos `streamline.rs` (parcial por grep) e `play.rs` (trechos). O código Rust não foi compilado nem auditado linha a linha.

## 2. DLLs envolvidas

| DLL | Origem | Função |
|---|---|---|
| `sl.interposer.dll` | Streamline | Ponto de entrada do Streamline: faz a ponte (proxy) entre o jogo/emulador e D3D12/DXGI e carrega os plugins. O app só carrega essa diretamente e valida assinatura via `WinVerifyTrust`. |
| `sl.common.dll` | Streamline | Plugin comum: serviços compartilhados entre features (memória, validação de presents). |
| `sl.dlss.dll` | Streamline | Plugin de DLSS Super Resolution; encaminha ao NGX (`nvngx_dlss.dll`). |
| `sl.dlss_g.dll` | Streamline | Plugin de DLSS Frame Generation (e Multi Frame Generation em RTX 50). |
| `sl.reflex.dll` | Streamline | Plugin do Reflex Low Latency (`slReflexSetOptions`, `slReflexSleep`). |
| `sl.pcl.dll` | Streamline | PC Latency (marcadores de latência: simulação, submissão, present). Exigido pelo Reflex e por FG. |
| `nvngx_dlss.dll` | NVIDIA NGX | Modelo/runtime do DLSS Super Resolution (versão 310.x no pacote). Pode ser trocada por versão mais nova do repositório `github.com/NVIDIA/DLSS`. |
| `nvngx_dlssg.dll` | NVIDIA NGX | Modelo de Frame Generation. |
| `nvapi64.dll` | Driver NVIDIA | Não é baixado; já vem com o driver em System32. Não encontrei referência no repositório do clone. |
| `amd_fidelityfx_loader_dx12.dll`, `amd_fidelityfx_framegeneration_dx12.dll` | AMD | FSR 3 Frame Generation (alternativa para quem não tem DLSS-G). |
| `D3D12Core.dll` | Microsoft | Runtime D3D12 mais novo (Agility SDK), só ao lado do `victory.exe`. |
| `MFGUnlocker.dll` | Terceiro | Libera DLSS-G em RTX 20/30. Descartado. |

## 3. Como cada coisa se aplica ao nosso projeto (freakshow)

Contexto: emulador Rust, i5-9400F (6 núcleos, sem SMT), RTX 5060 Ti 8 GB, gargalo de CPU, usuário rejeita Frame Generation por input lag.

- DLSS Super Resolution (`sl.dlss.dll` + `nvngx_dlss.dll`):
  - Reduz custo de GPU (renderiza em resolução menor e reconstrói). Não reduz custo de CPU: a emulação, tradução de comandos e lista de comandos continuam iguais.
  - Só ajuda se, em algumas cenas, a GPU também estiver no limite. Com 8 GB de VRAM e saída 1440p pode ajudar na memória, mas o ganho de fps em jogo limitado por CPU tende a ser nulo ou pequeno.
  - No clone, o DLSS só entra por interposição das chamadas `ffxDispatch` do título (`VICTORY_DLSS=1`). Há muito código específico (patches de imagem do executável do GTA VI, jitter/motion vectors do título). Não é reaproveitável de forma genérica; portar para o freakshow só faz sentido se o freakshow já tiver um ponto de upscaling equivalente.
- Frame Generation (`sl.dlss_g.dll`, `nvngx_dlssg.dll`): rejeitado pelo usuário; não baixar. Nota: o clone recomenda "mais de 60 fps de base" para FG, o que não é o nosso caso com CPU limitada.
- Reflex (`sl.reflex.dll`, `sl.pcl.dll`):
  - Em teoria o único item aqui que pode REDUZIR latência de entrada.
  - Situação no clone, honestamente: Reflex é ligado apenas porque o Frame Generation exige (`slReflexSetOptions` com modo Low Latency, `streamline.rs` ~linhas 930-944, log "needed by frame generation"). Os marcadores PCL são enviados no caminho do FG, e o doc diz explicitamente que `slReflexSleep` NÃO é chamado. Sem `slReflexSleep` no loop do frame o Reflex não faz o pacing que reduz a fila de render. Portanto o código novo não entrega o benefício de baixa latência por si só.
  - Esforço para integrar de verdade no freakshow: médio. É preciso carregar o interposer e criar o device pelo proxy do Streamline (manual hooking), enviar marcadores PCL (simulação/render/present) com o mesmo frame token, chamar `slReflexSleep` uma vez por frame no ponto certo da thread de simulação, e trocar o swapchain para o proxy. Isso é o mesmo trabalho invasivo que o clone já fez para FG (device proxy, swapchain proxy, queue proxy). Riscos: estabilidade do device, "presentCommon() was not observed", e VRAM extra.
  - Ganho real com CPU-bound: Reflex reduz latência quando a GPU é o limite (fila de render cheia). Em jogo limitado pela CPU a fila é curta de qualquer forma, então o ganho esperado é pequeno. Alternativas mais baratas: limitar o fps a alguns quadros abaixo do máximo, `maximum frame latency = 1` no swapchain, present com waitable object, e flip model com tearing permitido. Estas dispensam DLL da NVIDIA.
  - Reflex 2 / frame warp: NÃO está nesses arquivos (Streamline 2.14 é Reflex 1).
- NVAPI (`nvapi64.dll`):
  - Não há uso no clone. Já vem com o driver; não há o que baixar. No freakshow poderia servir para ler telemetria/clocks ou usar o hook de Reflex (SetSleepMode/Sleep/SetLatencyMarker), mas isso exige o SDK NVAPI (cabeçalhos e .lib, sob licença NVIDIA), não DLL nova. Fora do escopo desta pasta.
- AMD FSR 3 / MFG Unlocker / D3D12Core: não ajudam no gargalo de CPU. `D3D12Core.dll` só importa se o emulador do freakshow precisar de shader model 6.6 em Windows 10; no Windows 11 atual não é esperado ser necessário.

Resumo honesto: nada neste pacote ataca o gargalo de CPU. O único item com potencial real para o objetivo do usuário (menos input lag, sem FG) é o Reflex, e ele não está integrado de forma útil no clone (só como pré-requisito do FG).

## 4. Procedimento seguro proposto (nada baixado ainda)

1. Criar uma pasta nova e vazia fora do projeto e fora do clone, por exemplo `%USERPROFILE%\Downloads\nvidia-verif-AAAAMMDD\`. Não usar `nvidia-sdk\` do clone, não rodar nenhum `.cmd` ou `.ps1` do clone.
2. Baixar manualmente (navegador ou `curl.exe` próprio) só por HTTPS e só destas fontes:
   - O zip do Streamline pela página oficial de releases de `https://github.com/NVIDIA-RTX/Streamline/releases`.
   - Opcional: `nvngx_dlss.dll` mais novo de `https://github.com/NVIDIA/DLSS` (pasta `lib\Windows_x86_64\rel`).
3. Conferir o hash: o GitHub mostra o digest SHA-256 de cada asset da release; comparar com `Get-FileHash <zip> -Algorithm SHA256`. Anotar o hash do zip e de cada DLL. Se existir arquivo de hashes/notas de release da NVIDIA, usar também. Observação: o GitHub e o autor são a mesma fonte, então isso detecta corrupção e troca de arquivo, não um release comprometido.
4. Extrair em subpasta própria. Rodar `Get-AuthenticodeSignature` em cada DLL e exigir `Status = Valid` e assinante `NVIDIA Corporation`. Qualquer outro resultado: descartar.
5. Inspeção estática, sem carregar/executar as DLLs:
   - Imports/exports com `dumpbin /imports /exports` ou `llvm-objdump`/`pefile`, lendo só o arquivo.
   - Procurar `strings` suspeitas: URLs, `http`, `WinExec`, `CreateProcess`, `URLDownload`, chaves de registro, nomes de pipe.
   - Comparar a lista de imports com a esperada (D3D12, DXGI, kernel32, bcrypt/wintrust, nvapi, ngx).
6. Nunca carregar (nem `rundll32`, nem `LoadLibrary`, nem `victory upscaler-check`) as DLLs durante a verificação. Usar a pasta como arquivo morto.
7. Só então decidir se alguma entra no projeto, e copiar apenas as necessárias para o caminho do freakshow, mantendo a pasta de verificação como referência com os hashes anotados.

## 5. O que precisaria ser baixado (para pedir confirmação ao usuário)

| # | URL (HTTPS) | Arquivo | Tamanho (segundo os scripts) | Necessário? |
|---|---|---|---|---|
| 1 | `https://github.com/NVIDIA-RTX/Streamline/releases/download/v2.14.16/streamline-sdk-v2.14.16.zip` | `streamline-sdk-v2.14.16.zip` | cerca de 263 MB (zip completo) | Só se o usuário quiser avaliar DLSS-SR/Reflex. Contém todas as `sl.*.dll` e `nvngx_*.dll`. |
| 2 | `https://github.com/NVIDIA/DLSS` (pasta `lib\Windows_x86_64\rel`) | `nvngx_dlss.dll` mais novo | não consta nos scripts | Opcional; só se quiser um DLSS-SR mais novo que o 310.x do pacote. |
| 3 | `https://api.nuget.org/v3-flatcontainer/microsoft.direct3d.d3d12/1.614.1/microsoft.direct3d.d3d12.1.614.1.nupkg` | `D3D12Core.dll` | cerca de 22 MB | Só se o emulador pedir SM 6.6 em Windows 10. Já tem hash fixo e assinatura Microsoft. |
| 4 | `https://raw.githubusercontent.com/GPUOpen-LibrariesAndSDKs/FidelityFX-SDK/v2.4.0/Kits/FidelityFX/signedbin/...` | DLLs FSR 3 | cerca de 30 MB | Não (FG rejeitado). |
| 5 | `https://github.com/dashdogy/MFG-Unlocker/releases/download/v1.7.2/MFGUnlocker-v1.7.2.zip` | `MFGUnlocker.dll` | cerca de 5 MB | NÃO baixar: terceiro, sem utilidade. |

Mínimo para avaliar Reflex/DLSS-SR: só o item 1 (e opcionalmente o 2). Se o objetivo for apenas Reflex, a avaliação deve vir antes da decisão: o ganho esperado em CPU-bound é pequeno e a integração é invasiva.

Nota: o script usa extração por Range para pegar só cerca de 70 MB do zip. Fazendo à mão, pode-se baixar o zip completo de 263 MB; é mais simples de verificar por hash.

## 6. Pendências e ressalvas

- Os nomes e tamanhos dos arquivos dentro do zip do Streamline vêm só do texto do script e da documentação, não foram confirmados.
- Não verifiquei se a tag `v2.14.16` ainda é a mais recente ou se existem releases mais novas do Streamline (o script pina essa).
- Os SHA-256 de AMD, Microsoft e MFG vêm do próprio script do clone; só valem como referência de integridade, não de confiança. Confirme-os na fonte oficial antes de usá-los como verdade.
- Não foi feita análise completa do código Rust do clone.
