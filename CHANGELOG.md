# Changelog

## 0.5.9 - 2026-12-25

### Added

- Apply per-evaluation bone translations and local rotation deltas alongside
  morph overrides without editing the source clip. Rust and WebAssembly
  callers can start from a sampled clip or the rest pose.
- Solve host-defined two-bone arm IK after morph expansion and before Append
  and MMD IK. Targets support absolute positions and wrist offsets, optional
  elbow hints, blending, and a choice of wrist orientation behavior.

### Changed

- Compile native Bullet sources in parallel using Cargo's job budget.

## 0.5.8 - 2026-12-10

### Changed

- Speed up CCD IK by refreshing, between link steps, only the world matrices
  the solver reads next (the IK bone, the target, the links and their
  ancestors), and after the first step only those a link can still move. Each
  solve still ends with the full refresh, so evaluated poses are unchanged bit
  for bit; rigs whose Append grants form a cycle keep the full refresh after
  every step. Long-chain VMD bakes extract about 2x faster natively and about
  3x faster in WASM.
- Speed up IK-heavy rigs by reusing work in each IK solver's final refresh.
  Append and world matrix updates are cached per bone and reused when their
  inputs are bit-identical, and Append refreshes no longer allocate. Evaluated
  poses are unchanged bit for bit. A rig with 37 IK solvers evaluates about
  1.9x faster natively; typical rigs with only leg IK gain about 5-20%.

### Compatibility

- Public Rust API, C ABI, and WASM layouts are unchanged. Evaluated poses are
  unchanged. The minimum supported Rust version remains 1.87.

## 0.5.7 - 2026-11-29

### Changed

- Skip rigid-body lookups for empty Bullet contact manifolds.
- Speed up the VMD summary scan (`parse_vmd_summary` and the shared-context
  summary) by validating each bone and morph name once instead of decoding it
  for every key. Results, errors, and the C ABI are unchanged; a 300,000-key
  VMD scans in about 7 ms instead of 43 ms.

## 0.5.6 - 2026-11-24

### Fixed

- Skip PMX 2.1 flip (type 9) and impulse (type 10) morph payloads with their
  correct layouts during runtime import and morph-name scanning. Flip morphs
  previously used the impulse layout, and impulse morphs were rejected.
- Preserve the original path when the CLI reads an oracle summary file instead
  of converting it to a lossy string first.

### Changed

- Remove duplicated logic across the CLI, format readers and writers, FBX
  export, and runtime pose reduction. CLI text and JSON reports, exported
  files, and pose-reduction results are unchanged.
- Build cleanly with Rust 1.100, which reports new clippy lints and treats
  `ExitCode` as `#[must_use]`.

### Compatibility

- Public Rust API, C ABI, and WASM layouts are unchanged. The minimum supported
  Rust version remains 1.87.

## 0.5.5 - 2026-11-06

### Fixed

- Remove already-applied Append transforms when reconstructing local bone poses
  from physics world matrices. Preserve supplied poses when a parent inherits
  Append from a descendant, including sparse writeback and later reevaluation.
- Read the completed Bullet solver pose instead of interpolated MotionState
  output, removing a fixed-substep delay in physics bone writeback.
- Use PMX rigid-body rotation order (Ry * Rx * Rz) consistently for body
  construction and bone bindings. General descriptors and joint frames keep
  their existing rotation conventions.

### Distribution

- Shorten Linux and Windows CLI archive platform names to `linux-x64-gnu` and
  `windows-x64-msvc`. The universal macOS archive name is unchanged.

### Compatibility

- Public API and ABI layouts are unchanged. Physics results can change for
  Append-driven bones and compound-rotated PMX rigid bodies; consumers with
  compensations for the old rotation order or readback delay should revalidate.

## 0.5.4 - 2026-11-05

### Added

- Add an optional initial world-space effector position to standalone IK solves
  in Rust and the C ABI, preserving existing entry points and default behavior.
  The override participates in initial prechecks and is replaced by ordinary FK
  after the first link update.

### Fixed

- Parse sparse PMM model slots and model-free scenes, and resolve the selected
  PMM model by its persistent slot in CLI comparisons.
- Apply last-record precedence to duplicate VMD keys and terminate bone/morph
  lookup names at LF to match MMD loading behavior.
- Clarify that PMX localAxis is manipulation metadata, not an IK limit frame.
  Document standalone primitive composition limits and model-bound IK reset
  semantics, with regression coverage for shared links, Append and seek.

### Compatibility

- Existing IK APIs and ABI layouts are unchanged. Coupled Append/IK and retained
  MMD evaluation history still require model-bound runtime evaluation; the
  initial effector override does not turn a standalone chain into a PMX evaluator.

## 0.5.3 - 2026-10-23

### Added

- Expose retained IK history reset in Rust, the C ABI, Python, and WASM for callers
  that need independent pose samples or a fresh playback sequence.

### Fixed

- Match MMD CCD iteration budgets, per-link angle limits, fixed-axis projection,
  and constrained-axis processing more closely.
- Preserve layered IK effector state and append-dependent IK accumulators;
  correct rotation grants through chained sources and IK effector updates.
- Reduce numerical drift in long IK chains by preserving intermediate rotation
  matrices and matching native scalar rotation and append-scaling operations.
- Preserve Windows rounding during limited-axis Euler decomposition on Linux,
  avoiding divergent CCD iterations without relaxing oracle tolerances.
- Keep batch pose samples independent of worker count and requested frame order
  in the C ABI, WASM, and CLI diagnostics by resetting IK history per sample.

### Behavior and limitations

- Append-dependent IK can retain state across evaluations, including repeated
  evaluations of the same frame. Reset IK history before independent samples;
  resetting the local pose alone does not reset this history.
- Full original-MMD parity is not guaranteed. REM twist comparisons remain
  sensitive to initialization, evaluation timestamps, and snapshot timing.
- Preserve the manual morph overrides introduced in 0.5.2. Physics simulation
  remains host-owned; the C ABI and WASM wrapper remain experimental.

## 0.5.2 - 2026-09-20

### Added

- Accept sparse manual morph overrides during Rust and WASM clip/rest evaluation,
  before group expansion, bone morphs, Append transforms, and IK.
- Validate override indices and finite weights before changing the pose; omission
  restores sampled weights and repeated evaluation does not accumulate offsets.
- Keep the ordinary evaluation IK tolerance when applying manual morph input.

## 0.5.1 - 2026-09-13

Added backend-neutral physics callbacks for model-bound RuntimeRig evaluation.

### Added

- Added a synchronous native C ABI callback that receives the before-physics
  world matrices and writes physics results through fixed-size matrix and mask
  buffers before after-physics evaluation completes.
- Added the equivalent synchronous WASM callback with copied TypedArrays,
  validation of callback results, and recovery on subsequent evaluations after
  callback failure.

### Fixed

- Reject transferred WASM physics output buffers without trapping, so the
  RuntimeRig instance remains reusable after callback failure.

### Known limitations

- Physics simulation and coordinate conversion remain host responsibilities.
  Callbacks must complete synchronously and must not reenter the same instance.
  Existing native Bullet APIs remain available.
- The C ABI and WASM wrapper remain experimental. The MMDPACK limitations
  recorded for 0.5.0 still apply; this release does not freeze its V1 profile.

## 0.5.0 - 2026-09-08

Added model-bound host-rig evaluation and the first experimental MMDPACK
package integration. This release advances the workspace crates together so
the release CLI can use the package core from the workspace.

### Added

- Added `HostRigDefinition` and host-pose evaluation for preserving
  host-driven bones while PMX helper bones evaluate Append and explicitly
  declared IK goals.
- Added native C ABI support for host-rig evaluation, including ownership
  preservation through the existing Live physics frame, plus a stateless WASM
  wrapper and runnable host-rig smoke example.
- Added the experimental `mmd-anim-package` crate with bounded MMDPACK reader,
  packer, authenticated manifest and entry verification, strict metadata
  checks, PMX texture-binding validation, and draft KTX2 UASTC payload checks.
- Added `mmd-anim package header|inspect|verify|pack|unpack` for inspecting and
  transferring encrypted, codec-ready MMDPACK payloads without clobbering
  existing destinations.

### Known limitations

- MMDPACK remains Draft 0.2. Its wire format, codec profile, public
  configuration, and package API are experimental and may change before V1.
  Packing accepts codec-ready payloads; PNG/JPEG decoding, mip generation,
  texture encoding, WASM/FFI package APIs, and high-level PMX/VMD loading are
  not included. The `mmd-anim-package` crate is workspace-private for now, and
  the dependent CLI crate is also not published to crates.io; use release
  binaries or a workspace build.
- Host-rig mapping, retargeting, coordinate conversion, root motion, and
  display application remain host responsibilities. WASM exposes stateless
  pose evaluation; it does not add WASM Live physics.
- The C ABI, WASM wrapper, PMM document conversion, and Python binding remain
  experimental and may change before 1.0.

## 0.4.3 - 2026-08-27

Added native VPD pose interchange, corrected generated PMM scene data,
stabilized extreme PMX rigid-body masses, and added a repository-local MMD
quality measurement workflow.

### Added

- Added `mmd_runtime_export_vpd_pose_json` and
  `mmd_runtime_parse_vpd_pose_json` to convert between a camelCase JSON pose
  DTO and Shift-JIS VPD bytes through the native C ABI.
- Added the repository-local MMDDumper source and Python oracle runner for
  opt-in MMD recording, comparison, and deterministic aggregate Markdown
  reporting.

### Fixed

- Corrected generated PMM fixed-track expansion state and timeline fields so
  single-model PMX/VMD scenes load and play through the sampled frame range in
  MMD.
- Restored MMD-compatible IK behavior by retaining the first finite constrained
  candidate instead of treating the authored FK pose as the rollback floor.
- Tightened VPD parsing so truncated records, malformed tuples, invalid counts,
  invalid Shift-JIS, and lossy text export fail closed.
- Preserved fractional oracle sample timestamps while grouping comparisons by
  their logical integer frame.
- Clamped PMX-compatible dynamic and dynamic-bone effective Bullet masses to
  `1e6` in the shared PMX/typed-descriptor world builder while preserving the
  source descriptors, and exposed source/effective mass diagnostics for every
  adjustment.

### Known limitations

- MMD recording is a Windows GUI opt-in. The current preparation backend
  supports one model with body VMD bone and morph tracks; other scene channels
  remain fail-closed.
- The tracked aggregate quality report is a diagnostic baseline, not a claim
  that arbitrary model and motion pairs meet the numeric parity thresholds.
- The C ABI, WASM wrapper, PMM document conversion, and Python binding remain
  experimental and may change before 1.0.

## 0.4.2 - 2026-08-21

Added native VMD export from typed Bone/Morph SoA data for Maya and other
native hosts.

### Added

- Added the native `mmd_runtime_export_vmd_from_parts` C ABI. It validates
  typed Bone/Morph SoA input and low-density metadata, then returns an owned
  complete VMD 0002 buffer without performing file I/O.

### Known limitations

- The native API materializes validated SoA data through the existing VMD
  writer; streaming export and key reduction remain separate work.
- The C ABI, WASM wrapper, PMM document conversion, and Python binding remain
  experimental and may change before 1.0.

## 0.4.1 - 2026-08-13

Improved MMD knee IK parity and clip-switch physics reuse for native hosts.

### Added

- Added an experimental C ABI operation that rearms the next sequential
  clip-bake sample from its evaluated pose without paying the reset-settle cost
  when reusing a model-compatible Bullet physics world.

### Fixed

- Matched MMD's one-sided knee constraints by solving compatible knee links
  around the raw local X axis and preserving the authored pose as the rollback
  floor when a constrained IK candidate is worse.

### Known limitations

- Physics-world reuse requires the same compatible PMX model; hosts must rebuild
  the world when model compatibility is not guaranteed.
- The C ABI, WASM wrapper, PMM document conversion, and Python binding remain
  experimental and may change before 1.0.

## 0.4.0 - 2026-08-03

Expanded raw VMD diagnostics and versioned native-host ABI contracts.

### Added

- Added raw model-less VMD bone and morph keyframe readback, model-resolved
  bone keyframe readback, and source-order preservation for diagnostic hosts.
- Added an opt-in shared VMD context that parses input once and exposes a
  fixed summary, raw camera/light/self-shadow/property/IK channels, raw VMD
  byte fields, and model-aware clip construction.
- Added versioned feature flags, ABI shape checks, header symbol coverage, and
  native smoke coverage for the expanded VMD context contract.
- Added fail-closed CLI diagnostics tests for malformed VMD input while
  retaining compatibility-tolerated optional tails.

### Changed

- Extended native FFI introspection across authored animation channels while
  keeping caller-owned buffers, stable source ordering, and explicit optional
  capability checks.
- Reused the shared VMD parser and summary scanner so summary-only and
  keyframe readback paths validate the same input contract.

### Known limitations

- The C ABI, WASM wrapper, PMM document conversion, and Python binding remain
  experimental and may change before 1.0.
- Raw VMD readback is diagnostic/source data; it does not replace model-aware
  runtime evaluation or expose solved append/IK world poses.

## 0.3.3 - 2026-07-29

Model-aware VMD registration parity, PMM document-track evaluation, and
compiled animation-clip introspection for native hosts.

### Added

- Added PMMv2 document model-track conversion into runtime animation clips,
  including numeric GoldenOracle comparison and diagnosis against an explicitly
  selected PMM document motion source.
- Added explicit model-aware VMD registration that applies MMD fixed-axis
  projection and the registered 64-byte interpolation layout while preserving
  the existing raw VMD construction APIs for inspection and round trips.
- Added a versioned, read-only C ABI for enumerating compiled authored bone
  tracks and copying local keyframes with normalized quaternions and semantic
  translation/rotation Bezier curves into caller-owned buffers.

### Changed

- Routed model-paired CLI import, benchmarking, Golden comparison, FBX runtime
  bake, C ABI, and WASM clip construction through MMD registration semantics.
- Exposed authored bone-track accessors on `AnimationClip` and
  `MovableBoneTrack` without exposing internal Rust slices or solved IK/append
  world poses.

### Fixed

- Validated reachable PMM keyframe backlink chains and rejected malformed or
  cyclic timelines while ignoring unlinked records retained after MMD edits.
- Distinguished ordered PMM model slots from persistent model IDs and validated
  model-name selection in document order.
- Kept numeric diagnosis and comparison on the same selected motion source so
  raw VMD, registered VMD, and PMM document results are not mixed implicitly.

### Known limitations

- The C ABI, WASM wrapper, PMM document conversion, and Python binding remain
  experimental and may change before 1.0.
- Compiled bone-track introspection exposes authored local keys, not evaluated
  append/IK world poses or raw VMD bytes.

## 0.3.2 - 2026-07-24

Runtime-neutral reduced-pose curves, safer native host contracts, faster PMX
WASM payloads, and PMX morph metadata preservation.

### Added

- Added caller-owned C ABI enumeration for runtime-neutral DCC cubic reduced
  bone and morph tracks, including versioned descriptors, extensible key
  strides, normalized quaternion authority, and feature discovery.
- Added a typed WASM vertex-morph offset handle and a non-geometry JSON path
  that omits the duplicated vertex-offset payload for lower parse-time memory
  and serialization cost.

### Breaking changes

- Raised the experimental C ABI version from 2 to 3 and removed the
  Unity-specific `mmd_runtime_reduced_pose_unity_curve_count`,
  `mmd_runtime_reduced_pose_unity_curve_descriptor`, and
  `mmd_runtime_reduced_pose_unity_curve_keys` entry points, together with their
  Unity curve enums and record types.
- Unity consumers must migrate to
  `mmd_runtime_reduced_pose_generic_curve_info`,
  `mmd_runtime_reduced_pose_generic_curve_count`,
  `mmd_runtime_reduced_pose_generic_curve_descriptor`, and
  `mmd_runtime_reduced_pose_generic_curve_keys`. These return runtime-native
  model units, radians, sample-frame time, per-frame tangents, and unscaled
  morph weights; consumers perform handedness conversion, seconds and
  per-second tangent conversion, Euler/channel mapping, and morph percent
  scaling as required by the target runtime.

### Changed

- Enabled the existing runtime IK convergence break by changing the default
  tolerance from zero to `1e-4`, while preserving authored iteration counts and
  allowing callers to request exact zero tolerance explicitly.
- Clarified native model/instance lifetime ordering and kept reduced-pose curve
  data readable for the documented handle lifetime.

### Fixed

- Avoided unsupported `std::time::Instant` calls during reduced-pose reduction
  on `wasm32-unknown-unknown`; WASM reductions now run normally while native
  builds retain detailed reduction timings.
- Preserved all five PMX morph panel categories across binary parse/export,
  JSON compatibility defaults, FBX material splitting, and parts workflows;
  parts export now rejects unknown panel labels instead of coercing them to
  `other`.
- Rejected non-canonical boolean and curve-flag bytes, invalid or overlapping
  pointer ranges, aliased instance output views, undersized structs, and
  misaligned or overflowing caller-owned buffers in the experimental C ABI.
- Made native output-buffer failures initialize outputs consistently and report
  required counts without partial writes.

### Known limitations

- The C ABI, WASM wrapper, reduced-curve surface, and Python binding remain
  experimental and may change before 1.0.
- The WASM non-geometry JSON compatibility method still includes vertex morph
  offsets; consumers must opt into the new split payload methods to avoid the
  duplicate data.

## 0.3.1 - 2026-07-19

Python host integration, payload-free runtime model construction, consistent
CLI exit behavior, and named physics parameter exchange for the experimental C
ABI.

### Added

- Added an in-repository experimental Python binding based on `ctypes`, with a
  model-create, frame-evaluate, and free smoke path plus explicit ownership,
  opaque-handle, NULL/error, byte-buffer-free, and UTF-8 JSON policies.
- Added a header-to-Python ABI drift check and Python smokes for PMX/VMD parser
  JSON, geometry buffers, runtime frame evaluation, and IK primitives, including
  CI coverage against a real native library build.
- Added `mmd_runtime_physics_params_get_json` and
  `mmd_runtime_physics_params_set_json` for schema-versioned, name-keyed rigid
  body and joint parameter exchange through the experimental C ABI.
- Added a versioned typed model descriptor compiler and C ABI constructor for
  building runtime models without retaining PMX bytes, including bones, IK,
  append transforms, bone/group morphs, axes, and transform phases.
- Added Python helpers for typed model descriptors and fail-atomic live reload,
  including model/instance/physics replacement under a serialized generation
  lock.
- Added caller-owned Python array readback for world/skinning matrices and
  morph weights, plus low-level PMX/VMD evaluation and physics parameter APIs.
- Added shared C/Rust/ctypes ABI manifests and native release checks for header
  symbols, record layout, feature detection, and the complete Python test suite.

### Changed

- Standardized CLI process outcomes to exit `0` on success, `2` for argument
  errors, and `1` for execution errors.
- Unified PMX runtime import and host descriptors on the same canonical model
  compiler while retaining tolerant PMX sanitization at the format boundary.

### Fixed

- Improved CLI failures to preserve the input path and distinguish an explicit
  format selection from an automatically detected format.
- Made deeply nested group morph expansion stack-safe and reusable after
  warmup.
- Serialized Python reload, evaluation, readback, and close operations; failed
  physics replacement now poisons evaluation until a successful reload.
- Preserved printable C ABI diagnostics when source names contain embedded NUL
  bytes and included PMX object names in physics parameter errors.
- Restored public Python descriptor properties and Rust error text compatibility
  after descriptor validation consolidation.

### Known limitations

- The C ABI and Python binding remain experimental and may change before 1.0.
- v0.3.1 does not provide Python wheels or a PyPI package; Python consumers use
  the in-repository bridge and build or provide the native library themselves.

## 0.3.0 - 2026-07-16

Sparse pose reduction, host-driven physics integration, and expanded FBX
animation diagnostics.

### Added

- Added sparse pose reduction for linear/slerp, VMD Bezier, and DCC cubic
  curves, with opaque C ABI and WASM handles plus target-native Unity curve
  enumeration.
- Added `reduce-vmd` CLI support for reducing dense bone and morph tracks while
  preserving camera, light, self-shadow, and property tracks.
- Added fail-atomic host pose injection and atomic host-frame physics
  evaluation APIs, including gravity configuration, rigid-body binding
  introspection, and required-bone masks.
- Added physics-baked FBX animation output and maintainer diagnostics for PMX
  skin weights and FBX skin-cluster comparison.

### Changed

- Made offline physics bake frame zero seed-only, while live reset retains its
  solver settle step and world-state synchronization.
- Enabled the bundled Bullet physics backend by default for CLI, native API,
  and direct Rust builds; `--no-default-features` remains available for
  lightweight builds.
- Reduced pose reduction time and validation work through reusable scratch
  storage, parallel validation, long-track prefitting, and cached dependency
  data.
- Stabilized static VMD reduction so a reduced track is only selected when it
  does not increase the original key count.

### Fixed

- Fixed duplicate BDEF4 bone indices writing the same FBX control point more
  than once instead of merging their weights.
- Fixed runtime construction with an undersized IK count and tightened
  rotation-tolerance handling for near-identical reduced poses.
- Fixed Bullet reset, spring, and DynamicBone ownership behavior across live
  and offline host paths.

### Known limitations

- Reduced DCC cubic output prioritizes the requested pose-error constraints;
  tangent metadata can make an FBX file larger even when it contains fewer
  animation keys.
- FFI, WASM, sparse-curve, and native physics APIs remain experimental and may
  change before 1.0.

## 0.2.0 - 2026-07-11

FBX conversion, optional native Bullet physics integration, PMX IK axis
correctness, and release-quality local regression gates.

### Added

- Added FBX skeleton and animation conversion, including bones-only export,
  readable bone-name policy, diffuse texture copying, vertex BlendShapes, and
  morph-weight curves validated in Maya, Unity, and Blender.
- Added an optional native Bullet bridge and feature-gated C ABI for typed
  physics-world creation, reset, stepping, diagnostics, and sequential clip
  baking. The default FFI build remains Bullet-free.
- Added local GoldenOracle physics release gates and benchmark-history tooling
  for explicit baseline-not-worse checks.

### Changed

- Extended PMX runtime import and IK evaluation to honor local-axis and
  fixed-axis constraints, including rotated base poses and combined angle
  limits.
- Made the first sequential physics-bake sample seed-only after world creation
  or reset, so frame zero initializes from the evaluated animation pose without
  advancing simulation.
- Expanded the experimental host-facing FFI and WASM validation surface while
  preserving caller-owned hot-path output buffers.

### Fixed

- Fixed physics frame-zero initialization that could advance Bullet before the
  intended evaluated pose had seeded the world.
- Fixed fixed-axis IK correction loss when a non-identity base rotation and
  angle limits were active together.
- Fixed PowerShell 7 FFI release smoke runs treating Cargo's normal stderr
  progress output as a native-command failure.

### Known limitations

- GoldenOracle comparisons and real-asset physics baselines remain
  maintainer-local and are not required for normal crate tests.
- Some Unity-reference rigid-body diagnostics still contain known host/harness
  residuals; the accepted v0.2.0 local release baselines gate regressions from
  the current runtime rather than claiming cross-host bitwise parity.
- The FFI, WASM, and optional native physics surfaces remain experimental.

## 0.1.9 - 2026-07-03

CLI/API brush-up, FFI hardening, typed diagnostics, and CI-built CLI release
assets.

### Added

- Added PMX parts export, VMD sample export, VMD DTO export round-trip coverage,
  and runtime batch import JSON support to `mmd-anim-cli`.
- Added PMX geometry handle accessors, skinning-mode reporting, and parser
  model-name retention for host diagnostics.
- Added typed numeric and GoldenOracle comparison reports for summary,
  per-case, unsupported-case, root-motion, lag, IK residual, and import
  diagnostics.
- Added tagged-release CLI binary assets for Linux and Windows, with
  `SHA256SUMS`, to support other projects consuming `mmd-anim` from CI.

### Changed

- Split large CLI, runtime, PMM, PMX, FFI, and format helper implementations
  into smaller modules while preserving the external command/API surface.
- Shared byte-reader, Shift-JIS, format-writer, flat-model, runtime IK, morph,
  and world-matrix helpers across parser/runtime/FFI code paths.
- Moved CLI support helpers out of `main.rs` and adopted `anyhow` for
  incremental CLI error handling cleanup.

### Fixed

- Hardened FFI exported functions with panic/error guards and added
  `mmd_runtime_last_error_message` for native-host diagnostics.
- Added a CI header-symbol check so Rust FFI exports stay synchronized with the
  public C header.
- Fixed review-gate numeric/parser API issues and tightened compare report
  sampling behavior.

## 0.1.8 - 2026-06-29

Camera, light, and self-shadow sampling APIs and GoldenOracle regression gate
tooling.

### Added

- Added VMD camera sampling helpers to `mmd-anim-format`, with interpolated
  distance, position, rotation, FOV, and perspective state.
- Added caller-owned output-buffer C ABI sampling APIs for VMD camera, light,
  and self-shadow tracks, plus one-shot helpers:
  `mmd_runtime_vmd_sample_camera`, `mmd_runtime_vmd_sample_light`, and
  `mmd_runtime_vmd_sample_self_shadow`.
- Added caller-owned `Float32Array` WASM sampling APIs for VMD camera, light,
  and self-shadow tracks: `sampleVmdCamera`, `sampleVmdLight`,
  `sampleVmdSelfShadow`, `WasmVmdCameraTrack`, `WasmVmdLightTrack`, and
  `WasmVmdSelfShadowTrack`.
- Added `camera-numeric-dump` handling to numeric compare reports so
  `camera.current` GoldenOracle output can be gated through the same report
  shape as motion numeric checks.
- Added the `tools/golden-gate` Python gate for baseline-not-worse local
  release checks.

### Changed

- Replaced the pre-release JSON-returning and array-returning camera sampling
  APIs with caller-owned output-buffer APIs before the `0.1.8` release tag.
  This keeps hot-path C ABI and WASM sampling allocation-free.
- Documented intentional pre-release error-surface changes: WASM flat model
  validation reports bone input errors before IK errors, and truncated NMD
  payloads now surface as `UnexpectedEof` instead of `SectionOverflow`.

## 0.1.7 - 2026-06-27

Runtime IK/append correctness, batch evaluation APIs, schema crate
consolidation, and repository cleanup.

### Added

- Added batch parallel clip evaluation APIs for C ABI (`mmd-anim-ffi`) and
  WASM (`mmd-anim-wasm`), enabling multi-clip evaluation in a single call.
  FFI uses Rayon thread-pool parallelism; WASM evaluates sequentially.
- Added `--json` flag to `verify --mode numeric` for structured JSON report
  output. JSON mode is report-only (exit 0 regardless of mismatches) to
  support external gate tooling.
- Added PMX runtime metadata accessors: `PmxBoneFlags`, bone flag queries,
  and morph metadata for host-side inspection.
- Added WASM smoke harness (`harness/smoke.mjs`) for batch evaluation
  testing.

### Changed

- Absorbed `mmd-anim-schema` crate into `mmd-anim-cli`. Oracle and fixture
  types moved to `cli/src/schema.rs` and `cli/src/mmd_dumper_oracle.rs`;
  schema crate removed from workspace.
- Removed public local-only smoke artifacts: root `scripts/`, C# FFI smoke
  harness, PMM inspect/provenance fixtures, and hardcoded local `F:` paths.
- Moved `RELEASE.md` and `TESTING.md` to gitignored `docs/` as local-only
  development documents.

### Fixed

- Fixed PMX ordered append/IK evaluation: transitive append targets are now
  recomputed after IK source rotation changes across evaluation phases,
  fixing incorrect arm poses (e.g. Kotora forearm).
- Consolidated PMM internal helper naming and removed dead inspect code.

## 0.1.6 - 2026-06-25

Patch release for CLI overhaul, rig primitives, crates.io CLI publishing, and
PMX roundtrip fixes.

### Added

- Restructured CLI from flat subcommands to operation-based groups (parse,
  export, import, compare, bench, rig, golden, oracle, patch) with clap derive.
- Added magic byte format detection so the CLI can identify files without
  relying on file extensions.
- Added IK and append transform evaluation primitives extracted from the
  runtime, enabling host-side rig solvers to call individual solve steps.
- Added rig primitive C ABI (`mmd-anim-ffi`) and PMX rig spec extraction for
  native host integration.
- Added `rig inspect` CLI command for diagnosing rig specs from PMX files.
- Enabled crates.io publishing for `mmd-anim-cli` and `mmd-anim-schema`.
  `mmd-anim-cli` is now installable via `cargo install mmd-anim-cli`.

### Fixed

- Fixed PMX roundtrip DTO precision loss where vertex deform types
  (BDEF1/BDEF2/SDEF/QDEF) were not preserved, causing all vertices to be
  re-exported as BDEF4.
- Fixed JSON roundtrip serialization of non-finite f32 values (NaN, Infinity,
  -Infinity) in PMX DTOs. Added `json_f32` serde helper that encodes these as
  JSON strings and restores them on deserialization.
- Improved CLI output readability and help text.

## 0.1.5 - 2026-06-21

Patch release for PMX material split host import and parser API parity.

### Added

- Added `split_pmx_model_by_material` and `PmxMaterialSplit` DTOs to
  `mmd-anim-format` for Maya-style per-material mesh import. Each split mesh
  remaps vertices to local indices and prunes/remaps morphs: vertex, UV, and
  material morphs are filtered to the split mesh and remapped to local indices;
  group/flip morphs are pruned to surviving children through a fixpoint pass
  that preserves forward references; bone morphs are excluded as
  skeleton-shared, and impulse morphs are diagnostic-only.
- Added an opaque PMX material split C ABI handle to `mmd-anim-ffi`
  (`create`/`free`/`mesh_count`/`manifest_json` plus mesh-indexed geometry
  getters). `manifest_json` carries `originalMaterialIndex`,
  `originalVertexIndices`, `morphIndexMap`, and diagnostics.
- Added one-shot PMX geometry C ABI getters for parity with `WasmPmxGeometry`:
  `edge_scale`, additional UVs (with count, per channel), `material_groups`,
  SDEF `rw0`/`rw1`, and `qdef_enabled`.
- Added `parseVmdAnimationJson` and `WasmPmxGeometry.skinningModes` to
  `mmd-anim-wasm` for parser surface parity with the C ABI.

## 0.1.4 - 2026-06-19

Patch release for host-facing parser JSON and PMX geometry FFI.

### Added

- Added native parser FFI for VMD JSON, PMX non-geometry JSON, PMX skinning-mode
  JSON, and flat PMX geometry buffers so Unity and other hosts can reuse the
  Rust parsers without embedding Unity-side JSON parser implementations.

## 0.1.3 - 2026-06-12

Patch release for limited PMM writing and RabbitHole IK stability.

### Added

- Added limited PMM manifest/header export for the PMM data currently preserved
  by `PmmParsedManifest`, including project settings, initial model slots, and
  asset references.
- Added `export-pmm-scene` CLI support for creating a limited PMMv2 scene from a
  PMX model and VMD motion, with a reparse check and export summary.

### Changed

- Updated constrained IK solving to apply multi-axis limits during each link
  step and to use Saba-style total-axis solving for single-axis plane links,
  improving RabbitHole leg stability without the experimental TwoBone path.

### Fixed

- Fixed a RabbitHole regression where the left knee could visibly jitter around
  frames 780-800 after repeated IK iterations.

## 0.1.2 - 2026-06-06

Patch release for IK runtime tuning, diagnostics, and maintainer numeric
comparison coverage.

### Added

- Added configurable IK solve options for Rust runtime, C FFI, and WASM hosts:
  tolerance and an optional maximum iteration cap.
- Added IK runtime statistics so hosts and CLI diagnostics can inspect solver
  evaluations, executed iterations, tolerance breaks, rollback breaks, and max
  iteration exhaustions.
- Added PMX/VMD pair benchmark diagnostics, including REM Miku profiling support
  and PMX IK iteration summaries.
- Added unified `compare-numeric` maintainer diagnostics for camera, motion, and
  physics-coarse GoldenOracle manifests.
- Added a checked-in synthetic camera VMD fixture and documented maintainer
  testing workflow in `docs/TESTING.md`.

### Changed

- Relaxed the default IK tolerance from `1.0e-4` to `1.0e-2` to reduce wasted
  iterations after practical convergence.
- Optimized IK world-matrix updates to recompute only the affected evaluation
  suffix while preserving default solver semantics.

### Fixed

- Fixed `compare-numeric` mixed-kind manifest dispatch so each case is handled by
  its own `case.kind`.
- Fixed motion numeric comparison to fail on epsilon mismatches, missing inputs,
  and import errors instead of reporting success with only `maxAbsError`.

## 0.1.1 - 2026-06-05

Patch release for parser and host-facing ABI improvements.

### Added

- Added split PMX WASM geometry APIs so host integrations can fetch large geometry buffers separately from non-geometry JSON.
- Added parsed PMX SDEF and QDEF geometry fields, including SDEF helper vectors and QDEF active flags.
- Added repository policy automation to fail `main`-targeted pull requests unless they come from `develop`.

### Fixed

- Hardened PMX and VMD count validation.
- Updated PMX geometry test fixtures for the expanded parsed geometry shape.
- Rewrote the Japanese README in plainer language.

## 0.1.0 - 2026-06-04

Initial experimental release of `mmd-anim`.

### Included

- `mmd-anim`, the umbrella crate that re-exports the public runtime and format crates.
- `mmd-anim-runtime`, for MMD model arenas, animation clips, morphs, append transforms, IK, and matrix outputs.
- `mmd-anim-format`, for PMX, PMD, VMD, PMM, VPD, X, and VAC detection / parser DTO coverage, plus exporter roundtrip support for supported DTO slices.
- Workspace-local CLI, schema, C ABI, and WASM crates remain in the repository, but are not published to crates.io for `0.1.0`.

### Limitations

- API, ABI, and WASM surfaces are experimental and may change before `0.2.0`.
- PMD runtime import is partial and does not claim full renderer-side PMD parity.
- Full semantic PMM project graph exporter is not provided until a full project
  graph DTO exists. Lossless parsed-byte export for parsed PMM data and limited
  scene export exist; full graph export remains unfinished.
- MMDDumper / GoldenOracle and real-asset corpus checks are maintainer-local QA references, not public release dependencies.
