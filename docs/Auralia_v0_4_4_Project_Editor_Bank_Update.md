# Auralia v0.4.4 Update Note
## Project / Editor / Bank Boundary

Status: **Implementation Update / Delta Specification**

Target base:

```text
Auralia v0.4.3 Review-Integrated
```

This document describes the implementation changes that should be applied to an already-started Auralia implementation.

The primary design decision is:

> **An Auralia authoring project is created and built as a Cargo-based project, edited by the standalone Auralia Editor, and consumed by applications exclusively through compiled `.abank` files and the Auralia Runtime.**

---

# 1. Updated Top-Level Architecture

Auralia is divided into three explicit worlds.

```text
Authoring Project
  Cargo.toml
  Auralia.toml
  *.aur
  Audio / MIDI
  Rust / WASM / WebCLAP extensions
        |
        | Compile / Link
        v
Compiled Deployment
  *.abank
        |
        | Mount / Load
        v
Runtime Application
  Game / Web / App / Tool
  Auralia Runtime
```

Normative boundary:

```text
Authoring Project -> Compiler/Linker -> .abank -> Runtime
```

The Runtime MUST NOT depend on:

```text
Cargo.toml
Auralia.toml
*.aur
media source directories
Editor project metadata
Rust source code
```

The Runtime consumes only:

```text
Auralia Runtime library
*.abank
Host adapters / I/O providers
optional runtime-supplied external sources
```

---

# 2. Project Creation

Canonical command:

```bash
cargo create-auralia <project-name>
```

Example:

```bash
cargo create-auralia MyGameAudio
cd MyGameAudio
```

`cargo create-auralia` is implemented as a Cargo external subcommand executable:

```text
cargo-create-auralia
```

---

# 3. Generated Project Structure

Recommended initial structure:

```text
MyGameAudio/
├─ Cargo.toml
├─ Auralia.toml
├─ audio/
│  ├─ content/
│  │  └─ main.aur
│  ├─ mixer/
│  │  └─ main_mixer.aur
│  ├─ controls/
│  │  └─ controls.aur
│  └─ banks/
│     └─ main_bank.aur
├─ media/
│  ├─ audio/
│  └─ midi/
├─ plugins/
└─ target/
```

The exact folder layout may be customized by `Auralia.toml`.

For the v0.4.x authoring model, the project root contains:

```text
Cargo.toml
Auralia.toml
```

---

# 4. Role of Cargo

Cargo is the outer project/build shell of Auralia.

Responsibilities:

```text
Project creation
Workspace organization
Rust extension dependencies
WASM/WebCLAP extension builds
Auralia build command integration
Tool version coordination
CI entry point
```

Cargo does NOT define:

```text
Audio Event semantics
Mixer semantics
Bank runtime format
Runtime API
Authoring hierarchy
```

Those remain Auralia concepts.

---

# 5. Cargo.toml vs Auralia.toml

## Cargo.toml

Responsible for implementation/build dependencies.

```toml
[package]
name = "my-game-audio"
version = "0.1.0"
edition = "2024"

[workspace]
members = [
    "plugins/*"
]
```

## Auralia.toml

Responsible for audio-project configuration.

```toml
[project]
name = "MyGameAudio"
namespace = "019..."
language = "0.4"
authoring_sample_rate = 48000

[sources]
roots = ["audio"]

[media]
roots = ["media"]

[build]
default_profile = "desktop"
default_bank = "Main"
```

The Runtime never reads `Auralia.toml`.

---

# 6. Auralia Editor

Canonical application:

```text
AuraliaEditor.exe
```

Example:

```bash
AuraliaEditor.exe C:\Project\MyGameAudio
```

The Editor opens an existing Auralia project directory.

Project discovery:

```text
selected directory
    ↓
Auralia.toml
    ↓
Cargo.toml
    ↓
source/media/plugin roots
```

The Editor MUST NOT create a separate proprietary database that becomes the authoring source of truth.

Canonical authoring state remains:

```text
*.aur
Auralia.toml
Cargo.toml
media
plugin sources
```

Local-only Editor state remains in:

```text
.auralia/session/
```

---

# 7. Editor Responsibilities

Auralia Editor operates on the authoring project and provides:

```text
Content Tree
Mixer
Controls
Categories
Bank definitions

Property Matrix
Waveform editor
MIDI/Piano Roll
Timeline
DSP Graph
Event/Note processing
Profiler
Reference Viewer

P4 / Work Unit support
Semantic Editing
AI Semantic Editing

Build
Preview
Live Tuning
```

The Editor invokes the same compiler/build library used by the CLI.

There MUST NOT be separate Editor-only Bank semantics.

---

# 8. Build Commands

Canonical CLI:

```bash
cargo auralia check
cargo auralia build
cargo auralia build --profile web
cargo auralia build --profile desktop
cargo auralia fmt
cargo auralia test
```

The standalone CLI may also remain:

```bash
auralia build
```

However:

```text
cargo auralia ...
```

is the canonical project-facing workflow for v0.4.x.

---

# 9. Build Output

Recommended output:

```text
target/
└─ auralia/
   ├─ desktop/
   │  ├─ Main.abank
   │  ├─ Music.abank
   │  └─ Voice.ja-JP.abank
   └─ web/
      ├─ Main.abank
      └─ Music.abank
```

The Bank is the deployment artifact.

Source media, `.aur`, Cargo files and Editor metadata are not required in the deployed application.

---

# 10. `.abank` is the Runtime Boundary

The Bank is conceptually:

> **a compiled audio program/module**

It may contain:

```text
Compiled Audio IR
Event definitions
Mixer definitions/contributions
Parameters
States/Switches
MIDI / EventStream
Audio media
WASM/WebCLAP processors
Presentation metadata
Localization metadata
Streaming indexes
```

Runtime code SHOULD NOT recreate authoring semantics outside the Bank.

---

# 11. Runtime Integration

Application integration:

```text
Game.exe
├─ Auralia Runtime
└─ Content/
   ├─ Main.abank
   └─ Music.abank
```

The application does NOT need the original authoring project.

Example C-style lifecycle:

```c
AuraliaRuntime* runtime;

auralia_runtime_create(&config, &runtime);

AuraliaBankHandle bank;

auralia_bank_mount(
    runtime,
    "Content/Main.abank",
    0,
    &bank
);

auralia_event_play(
    runtime,
    bank,
    event_id,
    scope,
    &instance
);
```

---

# 12. Bank-Centric Public API

The application-facing mental model should be Bank-centric.

Conceptually:

```rust
let bank = runtime.open_bank("Main.abank")?;

bank.play("Player.Footstep")?;
```

or:

```rust
let event = bank.event("Player.Footstep")?;
event.play(scope)?;
```

The lower-level ResourceId API remains available.

---

# 13. Bank Exports

A Bank explicitly exports its public runtime interface.

```text
Main.abank

Exports
├─ Event Player.Footstep
├─ Event Weapon.Rifle.Fire
├─ Parameter Music.Intensity
├─ State Game.State
└─ Snapshot Pause
```

Only exported resources are guaranteed as stable application-facing entry points.

Internal resources may change between builds.

Treat Bank exports like a library/module public API.

---

# 14. Generated Runtime Bindings

The compiler SHOULD optionally generate strongly typed IDs/bindings.

Rust example:

```rust
pub mod events {
    pub const PLAYER_FOOTSTEP: EventId = EventId(...);
    pub const WEAPON_RIFLE_FIRE: EventId = EventId(...);
}

pub mod parameters {
    pub const MUSIC_INTENSITY: ParameterId = ParameterId(...);
}
```

Usage:

```rust
bank.play_id(events::PLAYER_FOOTSTEP);
```

Other targets may generate:

```text
C/C++ header
C# class
TypeScript module
Rust module
```

String lookup remains useful for tooling/debugging.

Generated IDs are preferred for shipping code.

---

# 15. Standalone Bank Use Case

A `SELF_PLAYABLE` Bank continues to support non-game usage.

```text
Music.abank
    ↓
Auralia Player
    ↓
default entry
    ↓
render(frames)
```

The Player consumes the compiled Bank, not the authoring project.

---

# 16. Web Use Case

```text
Auralia Project
    ↓
cargo auralia build --profile web
    ↓
Music.abank
    ↓
Web application
    ↓
Auralia Runtime WASM
    ↓
AudioWorklet
```

The web application receives only Bank assets and Runtime/Web adapter artifacts.

---

# 17. Unity / Unreal Integration

Recommended shape:

```text
Game Project
└─ Auralia/
   ├─ Runtime integration plugin
   └─ Banks/
      ├─ Main.abank
      └─ Music.abank
```

Unity/Unreal runtime integration MUST NOT parse `.aur` during normal playback.

Development/editor integration MAY know the authoring-project path for:

```text
Open in Auralia Editor
Build Banks
Live Connect
```

but playback still uses Banks.

---

# 18. Live Tuning Boundary

Live Tuning preserves the same architecture.

```text
Auralia Project
      │
Auralia Editor
      │
      │ debug/live protocol
      ▼
Game Runtime + loaded .abank
```

The Editor does NOT send source files to Runtime.

It sends semantic/debug commands:

```text
ResourceId
PropertyId
New value
```

Runtime overlays them through the Live Tuning layer.

Accepted changes return to source through:

```text
Live Tuning
    ↓
Commit to Source
    ↓
Semantic Transaction
    ↓
*.aur
    ↓
next Bank build
```

Permanent direction remains:

```text
Project -> Bank -> Runtime
```

---

# 19. Hot Reload vs Live Tuning

Hot Reload:

```text
Project changes
    ↓
Build new Bank generation
    ↓
publish new generation
```

Existing EventInstances retain old Event content generation.

Live Tuning:

```text
temporary runtime override
```

used when currently playing instances need immediate parameter/property changes.

Therefore:

```text
Hot Reload
= replace compiled content for new/future instances

Live Tuning
= temporary override on running content
```

---

# 20. P4 Relationship

P4 normally tracks:

```text
Cargo.toml
Auralia.toml
*.aur
plugin source
source media according to project policy
```

Generated/local:

```text
target/
.auralia/session/
.auralia/cache/
```

Bank output is typically produced by CI/package flow rather than used as collaborative source.

---

# 21. AI Relationship

AI edits the Auralia Project through Semantic Edit API.

AI MUST NOT edit compiled Bank bytes directly.

Normal path:

```text
User request
  ↓
Semantic query
  ↓
Semantic transaction
  ↓
*.aur
  ↓
Build
  ↓
.abank
```

Preview path:

```text
AI proposal
  ↓
Live Tuning
  ↓
Preview
  ↓
Commit Semantic Transaction
```

---

# 22. Implementation Impact on Existing Code

## P0 — Architecture boundary

Ensure:

```text
Runtime crate/library has no dependency on Authoring parser/project crates.
```

Recommended dependency direction:

```text
auralia-syntax
    ↓
auralia-semantic
    ↓
auralia-ir
    ↓
auralia-bank-writer

auralia-bank-format
    ↓
auralia-runtime
```

Runtime may depend on shared:

```text
IDs
Bank format
ABI definitions
runtime table schemas
```

but not:

```text
auralia-parser
auralia-project
auralia-editor
```

---

## P0 — Project generator

Add binary:

```text
cargo-create-auralia
```

Responsibilities:

```text
create directory
generate Cargo.toml
generate Auralia.toml
generate starter *.aur
generate ignore templates
create minimal playable example
```

---

## P0 — Editor project opening

Editor startup:

```text
Open Project Directory
→ read Auralia.toml
→ validate Cargo.toml
→ discover *.aur/media/plugins
→ construct semantic project model
```

No Editor-owned authoring database.

---

## P0 — Bank-only Runtime

Audit Runtime APIs and remove runtime requirements for:

```text
*.aur
Auralia.toml
Cargo.toml
source-media project paths
```

Runtime paths/locators refer only to:

```text
Bank
external source
I/O provider locator
```

---

## P1 — Bank export API

Introduce:

```text
enumerate exports
find export by name
lookup exported ResourceId
generated bindings
```

---

## P1 — Build output convention

Standardize:

```text
target/auralia/<profile>/*.abank
```

Editor and CLI use the same rules.

---

## P1 — Editor build integration

Editor Build invokes the same compiler/build service as:

```bash
cargo auralia build
```

No duplicate compiler implementation.

---

## P2 — Engine integration

Unity/Unreal integrations reference:

```text
Bank asset / Bank file
```

not authoring source objects.

Optional `AuthoringProjectPath` exists only for development convenience.

---

# 23. Recommended Crate / Binary Split

```text
cargo-create-auralia
    Project generator

cargo-auralia
    Cargo subcommand / CLI

auralia-project
    Auralia.toml / project discovery / build graph

auralia-syntax
auralia-semantic
auralia-ir
auralia-compiler
auralia-linker

auralia-bank
    shared Bank format definitions

auralia-runtime
    pure runtime

auralia-wasm-host

auralia-editor
    standalone editor executable

auralia-web
auralia-unity
auralia-unreal
```

Critical dependency rule:

```text
auralia-runtime
    MUST NOT depend on
auralia-project
auralia-syntax
auralia-semantic
auralia-editor
```

---

# 24. Recommended Initial Template

```text
MyAudio/
├─ Cargo.toml
├─ Auralia.toml
├─ .gitignore
├─ audio/
│  ├─ content/
│  │  └─ main.aur
│  ├─ mixer/
│  │  └─ mixer.aur
│  ├─ controls/
│  │  └─ controls.aur
│  └─ banks/
│     └─ main.aur
├─ media/
│  ├─ audio/
│  └─ midi/
└─ plugins/
```

The generated project SHOULD build immediately:

```bash
cargo auralia build
```

and produce at least one valid `SELF_PLAYABLE` demo Bank.

---

# 25. Updated Product Mental Model

Auralia should be explained as:

> **Create an audio project with Cargo, author it in Auralia Editor, compile it into `.abank`, and mount those Banks from any application using the Auralia Runtime.**

```text
Cargo Project
     │
     ├── Auralia Editor
     │
     ▼
Compiler / Linker
     │
     ▼
   .abank
     │
     ▼
Auralia Runtime
     │
     ├── Game
     ├── Web
     ├── Unity
     ├── Unreal
     └── Standalone Player
```

This boundary should be treated as a core architectural rule for subsequent implementation.
