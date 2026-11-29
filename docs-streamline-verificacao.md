# Verificacao do NVIDIA Streamline SDK v2.14.16

Data: 2026-11-28. Seguiu o procedimento de `docs-dlls-nvidia.md` (secao 4). Nada foi carregado nem executado.

## 1. Download
- Fonte: `https://github.com/NVIDIA-RTX/Streamline/releases/download/v2.14.16/streamline-sdk-v2.14.16.zip` via `curl.exe -L` (HTTPS).
- Pasta de trabalho (nova, fora de freakshow): `_verificacao-streamline` (zip, `extraido\`, `release-api.json`, `zip-inventory.txt`).
- Tamanho: 276016170 bytes (~263 MiB). Igual ao `size` da API.
- SHA-256: `32041E51DB0CAB709A271B72A352281B690C2ABBD669A827809401A5DD23956B`. **Igual** ao `digest` publicado pela API do GitHub (asset `streamline-sdk-v2.14.16.zip`).
- Ressalva ja dita no procedimento: hash e arquivo vem do mesmo host, entao isso prova integridade/ausencia de troca, nao ausencia de comprometimento da release.
- Release mais nova: **nenhuma**. `releases/latest` retorna `v2.14.16` (2026-10-16).

## 2. Extracao
- 511 entradas no zip. Todos os destinos foram validados contra a pasta raiz antes de extrair: 0 tentativas de zip-slip.
- Extraidos apenas 22 arquivos: `bin\x64\*` (sem `development\`), `license.txt`, `3rd-party-licenses.md`, `external\ngx-sdk\license.txt`.
- Inventario de executaveis/scripts no zip (so listados, nao extraidos nem executados): `tools\vswhere.exe`, `utils\reflex\FVSDKSetup.exe`, `PrintPCL.exe`, `ReflexTest.exe`, `ReflexTestEnable.exe`; `.bat`/`.cmd`/`.ps1`/`.sh`/`.py` de build e packman (`build*.bat`, `package.bat`, `setup.bat`, `tools\*.bat`, `tools\packman\*`, `utils\reflex\*.bat`, `source\plugins\sl.nis\nis_compile.py`). Lista completa em `zip-inventory.txt`.
- O zip tambem traz `_artifacts\sl.dlss_g\{Develop,Production}_x64` (a de Production tem o mesmo tamanho de `bin\x64\sl.dlss_g.dll`, 637056 bytes). As de `bin\x64\development` tem tamanhos diferentes e nao foram usadas.

## 3. Assinaturas e hashes (`bin\x64`, producao)
Todas as 16 DLLs: `Get-AuthenticodeSignature` = **Valid**, assinante `CN=NVIDIA Corporation, OU=<varia>, O=NVIDIA Corporation, L=Santa Clara, S=California, C=US`, timestamp `Entrust Timestamp Authority - TSA1`. Os certificados vencem em 2028 (`NvLowLatencyVk.dll` venceu em 16/01/2026, mas a assinatura segue Valid pelo timestamp; nao e usada).

| DLL | Versao | Bytes | Status | Thumbprint do signatario | Validade do cert | Copiada | SHA-256 |
|---|---|---|---|---|---|---|---|
| NvLowLatencyVk.dll |  | 57840 | Valid | 15F760D82C79D22446CC7D4806540BF632B1E104 | 16/01/2026 23:59:59 | nao | `2A77DC3E1C724B7EEA5755BE0AE7423752E79A2459FAE72181A9F00E3507E5D6` |
| nvngx_deepdvc.dll | 310.9.16.0 | 3104880 | Valid | 7B7B0B6697AFB438CF6F65A155F00E86676FB186 | 06/07/2028 00:59:59 | nao | `306556A9E64B90E9F94A6645C9425980A74A6EE47AE895BC10E3937EDFA77419` |
| nvngx_dlss.dll | 310.9.16.0 | 58956912 | Valid | 7B7B0B6697AFB438CF6F65A155F00E86676FB186 | 06/07/2028 00:59:59 | sim | `D00B5B0AB29C3CA101B70C3A5ECB3A01B7EF33766A3383A28A18623083E6123E` |
| nvngx_dlssd.dll | 310.9.16.0 | 48343664 | Valid | 7B7B0B6697AFB438CF6F65A155F00E86676FB186 | 06/07/2028 00:59:59 | nao | `B49435AE346F227FEAFE7BBE937D88277EA0EE7323975EC06488F377FDB46CEE` |
| nvngx_dlssg.dll | 310.9.16.0 | 7506544 | Valid | 7B7B0B6697AFB438CF6F65A155F00E86676FB186 | 06/07/2028 00:59:59 | sim | `8D59D49B36410DD6B62FEF2503A5871D347415BD85D943FA0848563A95DD50C7` |
| sl.common.dll | 2.14.16.0 | 843904 | Valid | B66776FC8E70C58ED98199E8391264C827AAC534 | 30/07/2028 00:59:59 | sim | `38EEA3B4209AFC455636EA372B5933D65FCC13BECEC6C84D101DCFC4D8648F75` |
| sl.deepdvc.dll | 2.14.16.0 | 376448 | Valid | B66776FC8E70C58ED98199E8391264C827AAC534 | 30/07/2028 00:59:59 | nao | `2D493DCCFEFDC0580DEB85AFC65E70AE36ADF77C6DD3C745C60623D9B8AC54F9` |
| sl.directsr.dll | 2.14.16.0 | 369792 | Valid | B66776FC8E70C58ED98199E8391264C827AAC534 | 30/07/2028 00:59:59 | nao | `E3BBAF3E5EB906A63B3F00413C2D1C4C585AB3A2EE1946FCFA9EE2D804001C8E` |
| sl.dlss.dll | 2.14.16.0 | 422016 | Valid | B66776FC8E70C58ED98199E8391264C827AAC534 | 30/07/2028 00:59:59 | sim | `18871EEA87C90345DA97D8109FAA81EA7D5840E8D99B51B55B0E46CFA177F84E` |
| sl.dlss_d.dll | 2.14.16.0 | 437376 | Valid | B66776FC8E70C58ED98199E8391264C827AAC534 | 30/07/2028 00:59:59 | nao | `8DFF36FD063094EB1F659E8D4DCD52C7423859A9C4A3DF3796084C48412D60AC` |
| sl.dlss_g.dll | 2.14.16.0 | 637056 | Valid | B66776FC8E70C58ED98199E8391264C827AAC534 | 30/07/2028 00:59:59 | sim | `3ED9538DF724993BEA8A050195A6A78B9C8C8A566D5B05ADE477AAB3C390E90F` |
| sl.interposer.dll | 2.14.16.0 | 652928 | Valid | B66776FC8E70C58ED98199E8391264C827AAC534 | 30/07/2028 00:59:59 | sim | `B1D7395AEBD7B9722841D64DCF7433680020B6A8E421F851C16D5BA0C2182EDF` |
| sl.nis.dll | 2.14.16.0 | 1155712 | Valid | B66776FC8E70C58ED98199E8391264C827AAC534 | 30/07/2028 00:59:59 | nao | `F9F3873C00E2737B22DF1BF7605D4FDC7978DBF2955DF4E152C5B52AADA13B79` |
| sl.nvperf.dll | 2.14.16.0 | 761472 | Valid | B66776FC8E70C58ED98199E8391264C827AAC534 | 30/07/2028 00:59:59 | nao | `DC5A820B97943C4D697A9DDEC59B0DCDE86ECADC093B401CF55980F7F89BE43B` |
| sl.pcl.dll | 2.14.16.0 | 360064 | Valid | B66776FC8E70C58ED98199E8391264C827AAC534 | 30/07/2028 00:59:59 | sim | `5698C38E722318681F215C9FE68E45B9BEDD51378ACC699D8EEE26E961E57770` |
| sl.reflex.dll | 2.14.16.0 | 388736 | Valid | B66776FC8E70C58ED98199E8391264C827AAC534 | 30/07/2028 00:59:59 | sim | `443577E869352436FF7EC8F4D9C90418D3E95368436CE219261E0F4F07A38122` |

## 4. Inspecao estatica (parser PE proprio em `python -I`, so leitura de bytes)
- Nenhum import de rede (ws2_32, winhttp, wininet, urlmon, iphlpapi) em nenhuma DLL.
- `sl.*`: importam KERNEL32, USER32/ADVAPI32 (somente `RegOpenKeyExW`, `RegGetValueW`/`RegQueryValueExW`, `RegCloseKey` e ETW `Event*`), SHELL32, ole32, MSVCP140/VCRUNTIME e CRT. `sl.interposer` importa `dbghelp.dll`; `sl.common` importa `dxgi.dll` e `d3d12.dll`. `sl.nvperf` importa `vulkan-1.dll` (nao copiada). Esperado para um interposer D3D/DXGI.
- `nvngx_*`: KERNEL32, VERSION, USER32, ADVAPI32 (apenas leitura de registro). Esperado.
- Strings: as URLs encontradas sao apenas pontos de distribuicao de certificado/OCSP/CRL (DigiCert, Entrust) da assinatura, mais URLs da NVIDIA em `sl.nvperf` (nao copiada). Sem `WinExec`, `ShellExecute`, `URLDownload`, `powershell`, `cmd.exe`, nomes de pipe nem chaves `Software\...` literais.
- Achado menor: todas as `sl.*` (inclusive as 5 copiadas; as `nvngx_*` nao) importam `CreateProcessW` de KERNEL32. E codigo comum do Streamline (provavel uso em tratamento de falha/diagnostico). Nao e indicio de malware, mas significa que a DLL tem capacidade de criar processos. Sem analise de disassembly. Mitigacao: assinatura valida, origem oficial, e nao carregar fora do nosso processo.
- Limite: analise estatica de imports/strings nao substitui engenharia reversa.

## 5. Licenca e redistribuicao
- `license.txt` (Streamline SDK): MIT. Permite uso, copia e distribuicao, desde que o aviso de copyright acompanhe. Os arquivos `sl_nvperf.h`/`sl_nvperf.dll` caem sob a licenca do Nsight Perf SDK (nao copiamos `sl.nvperf.dll`).
- `nvngx_dlss.license.txt` (NVIDIA SDK License + suplemento DLSS/NGX) cobre `nvngx_dlss.dll` e `nvngx_dlssg.dll`. Trechos relevantes:
  - 1.c: "Distribute any software and materials within the SDK ... as incorporated in object code format into a software application subject to the distribution requirements indicated in this license."
  - 4.b: "you may not distribute or sublicense the SDK as a stand-alone product."
  - 4.e: nao pode usar o SDK de modo que o sujeite a licenca open source que exija distribui-lo em codigo-fonte ou gratuitamente.
  - Suplemento 4: "You are required to notify NVIDIA prior to commercial release of an application ... that incorporates ... the DLSS SDK, NGX SDK".
  - Suplemento 1: DLSS/NGX licenciados apenas para uso em sistemas com GPUs NVIDIA.
- `reflex.license.txt` (Reflex): distribuicao permitida das partes marcadas como distribuiveis, "as incorporated in object code format into a software application", e so acessiveis pelo seu aplicativo.
- Conclusao: redistribuir as DLLs e permitido **embutidas num aplicativo**, nunca soltas como produto separado, e sob termos de licenca do aplicativo pelo menos tao protetivos quanto os da NVIDIA, com aviso previo a NVIDIA antes de lancamento comercial. Uso local, no nosso PC, nao e redistribuicao. Se o freakshow for publicado sob licenca copyleft (ex. GPL), 4.e conflita com incluir as `nvngx_*`. Nao e parecer juridico.

## 6. Decisao
Todas as assinaturas validas, hash do zip igual ao publicado, nenhuma release mais nova, nenhum zip-slip. **Copiadas** para `freakshow\bin\streamline\` (producao): `sl.interposer.dll`, `sl.common.dll`, `sl.dlss.dll`, `sl.dlss_g.dll`, `sl.reflex.dll`, `sl.pcl.dll`, `nvngx_dlss.dll`, `nvngx_dlssg.dll`, mais `LEIA-ME.txt`, `license.txt`, `nvngx_dlss.license.txt`, `reflex.license.txt`, `3rd-party-licenses.md`. Hash e assinatura das copias reconferidos (iguais aos originais). Nada apagado.
Nao copiadas: DLLs extras (`sl.nis`, `sl.dlss_d`, `sl.deepdvc`, `sl.directsr`, `sl.nvperf`, `nvngx_dlssd`, `nvngx_deepdvc`, `NvLowLatencyVk`) e a pasta `development`.
Lembrete do `docs-dlls-nvidia.md`: ter as DLLs nao entrega nada sozinho. `sl.dlss_g`/`nvngx_dlssg` so importam se Frame Generation for usado (o usuario rejeitou FG). O ganho de Reflex em jogo limitado por CPU e pequeno e a integracao e invasiva.
