# Integracao proposta: botao "Detectar meu PC" no launcher

Nada aqui foi aplicado: `Freak-Launcher.ps1`, `options.json` e `Play-Freak.cmd` NAO foram editados.
O detector (`tools\Detect-Hardware.ps1`) e somente leitura e nao grava nada, exceto o arquivo pedido em `-WriteEnv`.

## 1. Contrato do script

```
powershell -NoProfile -ExecutionPolicy Bypass -File tools\Detect-Hardware.ps1 -Json
```

Saida: um unico JSON ASCII (acentos escapados como `\uXXXX`, seguro em qualquer codepage). Campos usados pelo launcher:

| Campo | Uso |
|---|---|
| `recommendation.preset` | `performance` / `balanced` / `quality` (mesmos ids de `options.json`) |
| `recommendation.options` | `{ "<id da opcao>": "<valor>" }` -> grava direto em `opt.<id>` do `launcher-state.ini` e nos controles |
| `recommendation.env` | `{ "NOME": "valor" }` (so valores nao vazios), igual ao que iria para `launcher-env.cmd` |
| `profile` | `cpu_tier`, `gpu_tier`, `vram_tier`, `vendor`, `gpu_class` (para mostrar o resumo) |
| `detected` | CPU, RAM, GPUs (VRAM correta + fonte), disco do jogo, Python, tela |
| `warnings` | avisos (HDD, sem Python, RAM baixa, nao NTFS, so GPU integrada) |
| `explain` | lista de motivos, em portugues, de cada escolha |

Nao toca em mouse, console, log, painel F3 nem nas opcoes das abas Controls/Advanced.
Valida cada valor contra `options.json` (choice/toggle/number) e respeita o campo `hardware` de `launcher\options-extra.json`
(string `"amd"`, lista `["amd","intel"]` ou objeto `{vendor, cpu, gpu_class, min_vram_gb, max_vram_gb}`).
Teste: `-Fake <arquivo.json>` simula hardware; `-ExtraFile` aponta outro options-extra.json.
Dica: passe o `-Fake` como ARQUIVO (aspas dentro de argumentos de powershell.exe se perdem).

## 2. Botao no launcher (WinForms, PowerShell 5.1)

Colocar um botao `Detectar meu PC` perto da lista de presets. Codigo sugerido (nomes de controles/funcoes sao ilustrativos; adaptar aos do launcher):

```powershell
function Invoke-DetectMyPc {
    $script = Join-Path $Root 'tools\Detect-Hardware.ps1'
    if (-not (Test-Path -LiteralPath $script)) { [void][Windows.Forms.MessageBox]::Show('tools\Detect-Hardware.ps1 nao encontrado.'); return }
    $form.Cursor = [Windows.Forms.Cursors]::WaitCursor
    try {
        # em processo filho: nao polui o launcher e isola erros
        $txt = & powershell.exe -NoProfile -ExecutionPolicy Bypass -File $script -Json | Out-String
        $hw  = $txt | ConvertFrom-Json
    } catch {
        [void][Windows.Forms.MessageBox]::Show("Falha ao detectar: $($_.Exception.Message)"); return
    } finally { $form.Cursor = [Windows.Forms.Cursors]::Default }

    $g = $hw.detected.gpus | Where-Object primary | Select-Object -First 1
    $resumo = "CPU: $($hw.detected.cpu.name) ($($hw.detected.cpu.physical_cores) nucleos)`r`n" +
              "RAM: $($hw.detected.ram_gb) GB`r`n" +
              "GPU: $($g.name) - $($g.vram_gb) GB VRAM ($($g.class))`r`n" +
              "Perfil: CPU $($hw.profile.cpu_tier), GPU $($hw.profile.gpu_tier), VRAM $($hw.profile.vram_tier)`r`n`r`n" +
              "Recomendado: $($hw.recommendation.preset)`r`n"
    if ($hw.warnings.Count) { $resumo += "`r`nAvisos:`r`n - " + ($hw.warnings -join "`r`n - ") }
    $resumo += "`r`n`r`nAplicar preset e opcoes recomendadas?"
    # Botoes: Aplicar / Ver motivos (mostra $hw.explain) / Cancelar
    if ([Windows.Forms.MessageBox]::Show($resumo, 'Detectar meu PC', 'YesNo', 'Question') -ne 'Yes') { return }

    Set-Preset $hw.recommendation.preset            # funcao existente do launcher: marca o preset e carrega os valores dele
    foreach ($p in $hw.recommendation.options.PSObject.Properties) {
        if ($optionsById.ContainsKey($p.Name)) { Set-OptionValue $p.Name $p.Value }   # sobrescreve so o que o detector decidiu
    }
    Update-Controls                                  # redesenha tabs/controles
}
```

Regras de integracao:

1. Aplicar na ordem: primeiro o preset (o launcher ja sabe), depois `recommendation.options` por cima. Assim o estado fica coerente e o usuario pode editar depois.
2. Usar `recommendation.options` (por id) para gravar `opt.<id>=` no `launcher-state.ini`; `launcher-env.cmd` continua sendo gerado pelo gerador normal do launcher a partir do estado (nao use `-WriteEnv` no fluxo do launcher; ele serve para testes e uso manual).
3. Se o preset recomendado diferir de `balanced`, gravar `preset=<id>` normalmente; opcoes com `shader_cache: true` mudam o cache, entao avisar "primeira inicializacao pode demorar" se algum valor aplicado diferir do atual.
4. Mostrar `warnings` antes de confirmar (HDD, Python ausente, RAM < 16 GB, disco nao NTFS, GPU integrada).
5. Opcional: chamar a deteccao uma vez no primeiro uso (quando `launcher-state.ini` nao existe) e oferecer "Detectar meu PC" como sugestao, nunca aplicar sem confirmacao.
6. Detalhe de tempo: a deteccao leva ~1-3 s; se a VRAM nao puder ser lida por registro/nvidia-smi, o script chama o `dxdiag` da Microsoft (~5-20 s) como ultimo recurso. Rodar em `Start-Job`/Runspace se quiser manter a janela responsiva.
7. Botao secundario "Por que?" -> mostrar `explain` numa caixa de texto rolavel.

## 3. Uso manual / testes

```
powershell -NoProfile -ExecutionPolicy Bypass -File tools\Detect-Hardware.ps1 -Explain
powershell -NoProfile -ExecutionPolicy Bypass -File tools\Detect-Hardware.ps1 -Json
powershell -NoProfile -ExecutionPolicy Bypass -File tools\Detect-Hardware.ps1 -WriteEnv "%TEMP%\env-teste.cmd"
powershell -NoProfile -ExecutionPolicy Bypass -File tools\Detect-Hardware.ps1 -Fake fake-amd.json -Explain
```

Exemplo de `fake-amd.json`:
```json
{"cpu":{"name":"AMD Ryzen 5 5600","vendor":"AMD","cores":6,"threads":12,"mhz":3500},
 "gpus":[{"name":"AMD Radeon RX 7600","vram_gb":8}],"ram_gb":16}
```

## 4. Regras do recomendador (resumo)

- Preset `performance`: GPU integrada/fraca, VRAM <= 4 GB, ou CPU com <= 6 nucleos fisicos / clock < 2,8 GHz (jogo limitado pela CPU; liga os reducores de CPU do preset).
- Preset `quality`: so com CPU forte (>= 8 nucleos, >= 3,3 GHz) + GPU forte + VRAM >= 12 GB.
- Senao `balanced`.
- VRAM <= 4 GB: ESCALA 0.5, texturas 70%, buffers 512 MB. VRAM 6-8 GB: ESCALA <= 0.667, texturas 80-85%. ESCALA 1.0 nunca (perfil Series S), CONSOLA sempre `series-s`.
- Tela < 1080p: janela e modo reportado 1280x720.
- <= 4 nucleos: threads 2/2/2/2; >= 8 nucleos: THIN 6, demais 4; 6 nucleos: valores aprovados do catalogo.
- RAM < 16 GB: aquecimento de shaders limitado a 10 min e buffers 1024 MB.
- Opcoes com `hardware` em `options-extra.json` so entram se o hardware bater (ex.: `"amd"` so com GPU AMD).
