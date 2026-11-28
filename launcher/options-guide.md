# Freak launcher options guide

The game is CPU-bound in the emulator (all 6 cores busy, GPU about 44-64%). Lowering resolution barely helps; the CPU-side switches matter more. "Experimental" = not measured or not proven stable: turn it off if the image breaks or the game closes.

## How the start screen works
- **Presets** (top): **Max FPS** (lowest resolution, experimental CPU savers on), **Balanced** (your approved setup), **Quality** (best image this PC should sustain). The label next to them says "Custom" once you change anything so it no longer matches a preset (it goes back to the preset name if you return to its values).
- **Main tab** shows one card per **group**. Each card has a master selector that sets every variable of the group at once, and a **Details** button that opens the group's individual options (all of them remain available). A card that no longer matches any master button shows "- custom". The top card holds the always-visible controls: Xbox / PC button icons, Hide console window, Mouse aiming. These are not part of the presets.
- **All options (search)** tab lists every option of every group with its variable name and has a search box and "Reset to defaults".
- Master buttons: **Off** (switch the group's optional items off), **Default** (the approved values), **Max FPS**, **Max quality** (the Max FPS / Quality preset values of that group). Only the buttons that make sense for the group are shown.

## How to read the option texts
Every option's help text in the launcher follows the same order: what it does, what you gain (FPS / CPU / image / stability) and on what kind of PC, what it can cost (artifacts, crash, input lag, more VRAM, shader rebuild), and when to use it. "Not measured" means nobody timed it on this PC (i5-9400F, 6 cores, 8 GB card); only the figures marked measured are real. An option marked "rebuilds the shader cache" makes the next start slow.

## Groups
### Resolution & scale (Default / Max FPS / Max quality)
| Option | What it does | Gain / cost |
|---|---|---|
| 3D resolution | Internal render scale 0.5 / 0.667 / 0.75 (1.0 crashed on Series S, not offered) | Game is CPU-bound, so little FPS change; higher = sharper, more GPU. 0.75 untested |
| Own upscaler | Emulator's upscaler to the output size | Needed for 0.667; keep On |
| Console profile | Series S (1080p, about 5 ms faster) or Series X (4K) | Series X measured 3-5 FPS; rebuilds shaders |
| Window size / Reported display mode | Window size / resolution the console reports | Window is cosmetic; 3840x2160 is heavy and rebuilds shaders |
| VRAM for textures (%) / VRAM for render targets (MB) | How the 8 GB card is split | More textures vs. headroom; too little headroom spills to RAM (stutter) |
| Shader wait per frame | How long a frame waits for a missing shader | Longer = fewer missing objects, longer hitches; 0 = objects pop in |
| GPU buffer pool, Card buffers minimum, Card steps, Descriptor slots | Buffers kept on the card; slot counts | Fork author measured 420-450 -> 240-350 ms/frame with the switch set (not separately here); too few slots = DROP in F3 |

### Light & shadows (Default / Ray tracing (slow))
Indirect lighting: Flat (no dark blotches, approved), Normal (blotches), Ray tracing (about +40 ms/frame, not verified stable). Flat light brightness (0.70), Fog / air light cap (1.5 safe; 0.4 gave a black sun), Ambient stand-in (only for Normal), Water light skip (experimental, rebuilds shaders), Sun fallback log (log only). Changing the lighting rebuilds the shader cache.

### Image quality & fixes (Off / Default / Max quality)
Fixes that cost almost nothing and are on by default: NaN scrub (black sun, water glare), Water height readback (boats), BC7 rotation and Raw view clamp (black spots), Recheck changed textures, Typed UAV check (device loss), Null CBV (wrong values), Pool small textures (saves VRAM). Experimental: Texture look interval and Ambient settle (on in Max quality; small CPU cost), Thread ticket (recompiles shaders), Texture read-back kinds (fewer = less CPU, water may break). **Off** turns every fix off: not recommended.

### CPU performance (Off / Default / Max FPS)
| Option | What it does | Gain / cost |
|---|---|---|
| Card windows, Send only changed data | Fewer copies between CPU and GPU | CPU saver, experimental, not measured (copies are the biggest CPU item in our log: 36.5 ms / 43 MB) |
| Thread waits sleep, Wait backoff | Waiting threads sleep or yield instead of spinning (sleep overrides backoff) | CPU, experimental, not measured |
| Lean command recording, Skip repeated views, Remember texture views / target states, Root bind cache | Less CPU work per frame | CPU, experimental, not measured; off on any glitch |
| Constant-buffer patch (CBV) | Shaders read constants from bytes | About 4.7 ms/frame saved (measured); rebuilds shaders |
| Big buffers back in VRAM | Keeps 16-128 MB buffers on the card | FPS; more VRAM use |
| Fetch check, Game thread priorities, Keep card awake, Texture no-wait | Approved fork options | Stability/CPU. Texture no-wait trades skin artifacts for CPU: keep Off |
| Shader warm-up (+ time limit), Program build | Prepares shaders before start; normal or native exe | Less stutter, long first start; native 0-3% (guess) |

Off = the experimental savers off (the approved safe options keep their default).

### Interface and controls (shown directly on the Main tab)
| Control | What it does |
|---|---|
| Xbox buttons / PC keyboard icons | Xbox buttons (default) or PC keyboard icons; no FPS effect |
| Hide console window | Default on. Hidden: silent, progress and errors go to logs\ultimo.log; reopen settings with Freak-Settings.cmd |
| Skip frames | Skips expensive graphics passes: no FPS gain on this PC and worse water; keep Off |
| Mouse aiming... | Window for aiming / sensitivity / boost / deadzone / invert Y, with the 3D simulator. Written to input.ini. Defaults 1 / 0.81 / 1.6 / 0.017 / 0 |

### Diagnostics & advanced (Default / Max FPS)
Log level and F3 panel (Max FPS = errors only; neither changes the image), measurement (GPU timing makes the game much slower), crash breadcrumbs, ray-tracing builder, and every thread/pipeline switch (thread counts tuned for 6 cores, Relay, Join, Indirect, retired/spans/sync, fused compare, Placed order, Pipeline book...). They are mostly on by default as part of the approved setup and were not measured one by one: change one at a time. Warnings: **PATCH_CONSTANTES must stay off** (doubles GPU time, measured); **Texture size cap** closed the game at 64 and 256; BVH miss is untested.

### Extra options (options-extra.json, options-loop.json)
All off by default and none measured on this PC; they come from other forks or from code review. Turn on ONE at a time and compare ms/frame in F3.
| Option | Expected / risk |
|---|---|
| Mark descriptors (PORT_2) + check pages / interval | Biggest CPU saver of the list (heap-sync thread about 15 ms); HIGH risk (corrupt descriptors, device removed). Heap records at submit works best with it |
| Texture queue bitmap, Short remap lock, Readers after the placed copy, Small title fills, Touched-copies list | Less lock waiting on the CPU; low-to-medium risk, stale data possible |
| Texture levels on demand + Sparse texture fix | Saves 2-3 GB VRAM (8 GB cards); needs both; medium risk |
| Extra pipeline wait for bake, Catch panic when making a pipeline, Shader cache key, Hold alias texture | Shader/stability helpers; low risk; the cache key is for developers |
| Helper threads (wide), Threads on the biggest cache (X3D), Dedicated submit core, Emulator GPU | Hardware-specific; Dedicated submit core makes 6c/6t CPUs worse; X3D only for stacked-cache Ryzen |
| Frame interval, FPS the game believes it has | Only for PCs already above 30 FPS; patches game bytes |
| Title copies / stores beside the guards, Learn write sites, In-place title memory | Cut guarded-write faults (about 590 per frame) or copies; medium risk; In-place locks up to 4 GB of RAM |

Not supported (not listed): frame generation, DLSS, FSR.

## Adding options (options-extra.json)
Put new options in `launcher\options-extra.json` using the options.json schema (see CONTRACT.md). Give each one `"group": "<id>"` (res, light, imgfix, cpu, advanced, ...) and, if useful, `"modes": {"off": "0"}` to control what the group's master buttons do. New groups can be declared in the same file under `"groups"`. Run `Freak-Launcher.ps1 -Check` to validate.

## Launcher header
- **Detect my PC**: reads CPU/GPU/VRAM/RAM/disk (read-only), shows the recommended preset, warnings and reasons, and applies them only after you press Apply. It never touches Xbox/PC buttons, console, mouse aiming or Skip frames, and never switches on experimental / needs-test options (it only lists matching ones as suggestions).
- **Interactive map**: opens the GTA VI interactive map (gtabase.com) in your browser. Needs internet.
- The **i** buttons next to every option and control show what it does (hover, click or Tab to them).
- **Mouse aiming** keys (all read by the game): enable, invert Y, sensitivity 0.05-20, camera boost 0.5-4, deadzone 0-0.9, on/off key (F4). "Save settings" writes them to input.ini immediately.
