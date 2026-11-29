# Loop 7c notes: black ground, texture refresh cost, low commit

Everything below is read from the code and the logs of the main folder. Nothing was run or
measured. All new behaviour is behind a switch and off by default.

## Why the ground stays black (probable causes, most likely first)

1. `texture.rs` `Staging::refresh_timed`, partly mapped texture: it is read again at most every
   30 frames (4-6 s at 5-9 fps). The texture pass (`draw.rs`) uploads a streaming texture "with what
   is there" each time more is mapped, but that upload takes the staging buffer as the last read
   left it. A mip step that lands inside the 30 frames is not detiled; if no later step comes, the
   large mips stay zero (black or pixelated) until something else makes the slot due. Fix behind
   `VICTORY_PARTIAL_GROW=1`: read again as soon as `mapped_bytes` (the runtime's own view table,
   cheap) is larger than at the last read.
2. `draw.rs` waits between looks: a slot whose memory is not mapped (or no more mapped than before)
   is looked at again after `most` frames, `(4000 / ms between passes).clamp(16, 256)`. The passes
   run several times a frame, so `most` sits at 256 frames (30-50 s at 5-9 fps). Existing switch
   `VICTORY_TEXTURE_LOOK_MS=1000` makes it 1 s of the clock. Not my file; try that switch first.
3. `descriptor/host.rs` `Due::order`: slots looked at before come first, then fresh ones newest-first,
   interleaved with the oldest. Nothing prefers terrain, large or low-mip slots; the byte cap
   (16 MB critical, 64 MB pressure, and the upload reserve of 512 MiB) ends the pass after one big
   texture (a single texture may cross the cap). Not my file; suggestion: order the due list by
   first-level size ascending so small and low-mip slots are shown before the big ones.
4. `residency.rs`: under 512 MiB of free commit `admit_texture_pass` refuses the whole pass.
   With a 2.7 GB page file the headroom sat under 1.5 GiB in about 30 percent of the samples
   (lowest 303 MB), so these frames upload nothing.

## Cost of TEX REF (read, hash, detile)

Per refresh: kernel copy of the title memory (about 0.3-0.6 ms per MB), a 128-bit digest, then the
detile of every mip. The digest and detile are cheap next to the copy (the code comments say the
digest was 4 times cheaper than a cryptographic one and the detile 0.07 ms/MB), so SIMD would not
change much; the work to save is whole reads. Two sources:

- every guarded texture is read and hashed at every check for its first 64 frames ("hot"), 9 s at
  7 fps, for every texture that streams in: `VICTORY_TEXTURE_HOT_FRAMES=<n>` (default 64);
- a guarded texture with no write seen is hashed every 8 frames: `VICTORY_TEXTURE_HASH_EVERY=<n>`.

Threaded detile was not added: the CPU is at 98-100 percent on 6 cores, so it would move work, not
remove it.

## Behaviour under low commit

- `VICTORY_COMMIT_RESERVE_MB=<n>`: the reserve under which texture passes stop (512; bakes n/2,
  new upload blocks 2n). The adaptive ramp of `VICTORY_COMMIT_ADAPT` follows it.
- `VICTORY_COMMIT_TRICKLE=<floor MiB>`: between the floor and the reserve one slot every 100 ms is
  admitted instead of none.
- `VICTORY_COMMIT_RELEASE=<ms>` (1 = 500): while commit is critical (under 1536 MiB), idle texture
  staging buffers are let go after that many ms instead of 2-10 s.
- Real fix remains a larger page file (Set-PageFile.cmd).

## Tests

`cargo test -p victory-gpu --lib residency`: 7 pass (two new: reserve scaling and defaults, trickle).
`cargo check -p victory-gpu` is clean of new warnings. The known flaky or failing tests were not run.

## Left out

- Low mips first under pressure (needs a change in the host copy's first level, `draw.rs` and the
  host copy's growth path; too risky without a run).
- Reordering the due list and the 256-frame default (files of other agents).
- Parallel detile, SIMD digest (see above).
