<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="branding/logo/xmlhawk-logo-dark.svg">
    <img src="branding/logo/xmlhawk-logo-light.svg" width="420" alt="XMLHawk">
  </picture>
</p>

<p align="center">
  <strong>Structure without limits.</strong><br>
  The open-source XML workbench.
</p>

<p align="center">
  <a href="https://github.com/afloresdz/XMLHawk/releases"><img alt="Latest release" src="https://img.shields.io/github/v/release/afloresdz/XMLHawk?include_prereleases&sort=semver&label=release&color=46E0B8&labelColor=101820"></a>
  <a href="https://github.com/afloresdz/XMLHawk/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/afloresdz/XMLHawk/actions/workflows/ci.yml/badge.svg"></a>
  <a href="#license"><img alt="License: MIT or Apache-2.0" src="https://img.shields.io/badge/license-MIT%20OR%20Apache--2.0-2D4864?labelColor=101820"></a>
  <a href="#download"><img alt="Platform: Windows 10 and 11" src="https://img.shields.io/badge/platform-Windows%2010%20%7C%2011-2D4864?labelColor=101820"></a>
  <a href="https://www.rust-lang.org"><img alt="Built with Rust" src="https://img.shields.io/badge/built%20with-Rust-2D4864?logo=rust&labelColor=101820"></a>
</p>

<p align="center">
  <a href="#download">Download</a> ·
  <a href="#features">Features</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#roadmap">Roadmap</a> ·
  <a href="#building-from-source">Build</a> ·
  <a href="#contributing">Contributing</a>
  <br>
  <b>English</b> · <a href="README.es.md">Español</a>
</p>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/screenshots/light-theme.png">
  <img alt="XMLHawk showing an XML catalog in the grid view: repeated elements as tables, outline on the left" src="docs/screenshots/grid.png">
</picture>

XMLHawk is a desktop editor for XML and XSD, written in Rust. Browse documents as
nested tables, explore schemas as diagrams, validate as you type, and let the
schema guide every edit. It is free, open source and a single portable
executable: no installer, no runtime, no account and no telemetry. The only
thing it fetches from the Internet is the schemas your documents point to, and
that can be turned off.

> [!NOTE]
> XMLHawk is in early development (0.x preview builds). The core features work,
> but expect rough edges. [Bug reports and ideas](https://github.com/afloresdz/XMLHawk/issues)
> are very welcome.

## Highlights

<table>
  <tr>
    <td width="33%" valign="top">
      <h3>Grid view</h3>
      Repeated elements become tables you can edit in place. Graphical edits
      are applied as text patches, so your indentation, quotes and comments
      stay untouched.
    </td>
    <td width="33%" valign="top">
      <h3>Schema diagrams</h3>
      Explore XSD content models: sequences, choices, cardinality, attributes,
      documentation and type inheritance, expanded on demand.
    </td>
    <td width="33%" valign="top">
      <h3>Validation as you type</h3>
      XSD validation with precise messages. Errors are marked in the grid, the
      text and the outline, and are rechecked after every change.
    </td>
  </tr>
  <tr>
    <td width="33%" valign="top">
      <h3>Schema-aware editing</h3>
      Side panel and autocompletion with the elements, attributes and values
      the schema allows at each point, inserted in the right place.
    </td>
    <td width="33%" valign="top">
      <h3>Generate samples and schemas</h3>
      Create a valid sample document from an XSD, or infer an XSD from an XML
      document, with data types and enumerations.
    </td>
    <td width="33%" valign="top">
      <h3>XPath 3.1</h3>
      Evaluate expressions and see the matching nodes highlighted in the grid
      and in the text.
    </td>
  </tr>
</table>

## Screenshots

<table>
  <tr>
    <td width="50%"><img src="docs/screenshots/schema-diagram.png" alt="XSD schema diagram"></td>
    <td width="50%"><img src="docs/screenshots/validation.png" alt="Validation error marked in the grid and listed in the panel"></td>
  </tr>
  <tr>
    <td align="center"><sub>XSD schema diagram</sub></td>
    <td align="center"><sub>Validation: the error is marked in the grid and listed below</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/screenshots/entry-helpers.png" alt="Entry helpers panel and drop-down list in the grid"></td>
    <td width="50%"><img src="docs/screenshots/xsd-generation.png" alt="Generate XSD schema dialog"></td>
  </tr>
  <tr>
    <td align="center"><sub>Entry helpers: allowed elements, attributes and values</sub></td>
    <td align="center"><sub>Generating an XSD schema from a document</sub></td>
  </tr>
</table>

<details>
<summary>Text view</summary>

![Text view with syntax highlighting](docs/screenshots/text.png)

</details>

## Download

| Platform | Status | Get it |
|---|---|---|
| Windows 10 / 11 (64-bit) | Preview builds | [Latest release](https://github.com/afloresdz/XMLHawk/releases) |
| Linux | Build from source | [Building from source](#building-from-source) |
| macOS | Not tested yet | — |

Download `xmlhawk-<version>-windows-x64.exe` and run it; it is portable and needs
no extra DLLs. Each release is built and started on Windows by
[GitHub Actions](.github/workflows/release.yml) before it is published.

> [!TIP]
> The executable is not code-signed yet, so Windows SmartScreen may show a
> warning: choose **More info → Run anyway**. To check the download, compare
> `Get-FileHash .\xmlhawk-<version>-windows-x64.exe` (PowerShell) with the
> `.sha256` file of the release.

## Quick start

1. Start XMLHawk. Without files to open, it shows a sample catalog and its schema
   to try things out.
2. Open your own files with **Ctrl+O**, by dragging them onto the window, or
   from the command line: `xmlhawk.exe orders.xml orders.xsd`.
3. Press **F8** to validate. A document finds its schema through
   `xsi:noNamespaceSchemaLocation` / `xsi:schemaLocation`; to link one, use
   **XML → Assign schema…**.
4. No schema yet? **XML → Generate XSD schema…** infers one from the document.
   Already have one? **XML → Generate sample XML…** creates a valid example.

### Keyboard shortcuts

| Action | Shortcut |
|---|---|
| New, open, save, save as | Ctrl+N, Ctrl+O, Ctrl+S, Ctrl+Shift+S |
| Close tab | Ctrl+W |
| Undo, redo | Ctrl+Z, Ctrl+Y (or Ctrl+Shift+Z) |
| Text, grid, schema view | Ctrl+1, Ctrl+2, Ctrl+3 |
| Check well-formedness | F7 |
| Validate against the schema | F8 |
| XPath | F10 |
| Pretty-print | Ctrl+Shift+F |
| Autocomplete (text view) | Ctrl+Space |
| Zoom the schema diagram | Ctrl + mouse wheel |
| Move around the diagram | Drag the background, or drag with the middle button |
| Show or hide the outline panel | Ctrl+B |

## Features

<details open>
<summary><b>Grid view</b></summary>

- The document as nested blocks: name on the left, content on the right.
- Repeated sibling elements (for example several `<book>`) are shown as a
  **table**: one row per element and one column per attribute or child.
- **Double-click** to edit values, text and names; values with a closed list
  open a drop-down.
- **Right-click** to add an attribute or a child, insert after, duplicate,
  delete or copy the XPath.
- Edits are applied as patches to the text: the original indentation, quotes and
  comments are preserved.

</details>

<details>
<summary><b>Schema view (XSD)</b></summary>

- List of global components: elements, complex and simple types, groups and
  attribute groups.
- Content model diagram: sequences, choices, `all`, cardinality (`0..∞`),
  optional items with a dashed border, repeatable items with a stacked box,
  attributes, documentation and inheritance by extension.
- On-demand expansion (with recursion detection), *Expand all* and zoom.
- Drag the background (or drag with the middle button anywhere) to move around
  the diagram. Hide the outline panel (**Ctrl+B**) and the component list (the
  button above the diagram) to give it the whole window.
- Annotations of elements, types and attributes are shown under each box, with
  their line breaks (for example a list of codes); hover a box for the full text.
  Allowed values (enumerations) appear under the type of each element and
  attribute.
- Schemas pulled in with `xs:include` and `xs:import` (also `xs:redefine` and
  `xs:override`) are loaded too: their components are listed by file, the
  diagram follows references into them, and *Go to definition* opens the file
  that defines each component. A missing file is reported and the rest still
  loads.

</details>

<details>
<summary><b>XSD validation</b></summary>

- Validates against the schema the document references, also loading its local
  `xs:include` and `xs:import`. If a schema is open in another tab, its unsaved
  version is used.
- Content models (sequence, choice, `all`, groups, `any`, substitution groups),
  required, prohibited and unexpected attributes, built-in simple types, facets
  (pattern, enumeration, lengths, ranges, digits), lists and unions, `xsi:type`,
  `xsi:nil`, fixed values and `ID`/`IDREF`.
- Identity constraints: `xs:key`, `xs:unique` and `xs:keyref` (duplicate values,
  missing key fields and references to keys that do not exist), with the error
  marked on the field itself.
- **Remote schemas**: `http://` and `https://` locations (and the files they
  include with relative paths) are downloaded in the background and kept in a
  local cache. Validation runs again by itself when a download finishes.
  - Once a day the server is asked whether each cached schema has changed (a
    conditional request: if nothing changed, the file is not sent again). A newer
    version replaces the cached one and is reported in *Messages*; offline, the
    cached copy keeps working.
  - *XML → Downloaded schemas…* lists each schema with when it was last updated
    and last checked, and can check for updates now or clear the cache.
    *Reload included schemas* in the schema view also checks its remote files.
  - Turn downloads off in *XML → Download schemas from the Internet*.
- Messages say what was expected at each point.
- In an XSD, F8 checks that all its references (types, groups, elements) resolve,
  including those defined in its included and imported schemas.

</details>

<details>
<summary><b>Entry helpers</b></summary>

- **Elements** that can go inside and after the selected one, in schema order.
  Clicking one inserts it at the right position, with its required attributes
  and children. Missing required elements are highlighted.
- **Attributes**: present, missing (required ones in red) and their type.
- **Values**: allowed values (enumerations, `true`/`false`) and facets.
- In the text view, **autocompletion** after `<`, after a space inside a tag and
  inside attribute quotes, plus automatic indentation on Enter.

</details>

<details>
<summary><b>Sample XML generation</b></summary>

- Creates a document that is **valid for the schema**: choose the root element,
  whether to include optional elements and attributes, how many copies of
  repeatable elements, and whether to fill text with sample data.
- Values follow each type: enumerations, numeric ranges, lengths, digits, dates
  and **patterns** (for example `97[89][0-9]{10}` for an ISBN).
- The new document opens linked to its schema and is validated right away.

</details>

<details>
<summary><b>XSD schema generation</b></summary>

- Infers which children each element has and in what order (a sequence, or a
  repeatable choice when the order varies), which are required or repeated,
  required attributes, mixed content, unqualified elements and other namespaces
  (`xs:any`).
- Detects data types (boolean, integer, decimal, date, time, date-time, URI) and
  turns short lists of repeated values into **enumerations**. Codes with leading
  zeros or long digit strings (an ISBN) stay as text.
- Two layouts: anonymous types nested in each element, or one named complex type
  per element. If the document is saved, the schema can be saved next to it,
  assigned and used for validation in one step.

</details>

<details>
<summary><b>Everything else</b></summary>

- Text view with syntax highlighting, line numbers and errors marked in place,
  in sync with the other views.
- **XPath 3.1**, powered by [xee](https://github.com/Paligo/xee).
- Pretty-print that leaves mixed content alone.
- Undo and redo, tabs, drag and drop, recent files.
- UTF-8 (with or without BOM), UTF-16 and ISO-8859-1; files are saved in the
  encoding they were opened with.
- Interface and messages in **English and Spanish** (*View → Language*); the
  system language is used the first time.
- Dark and light themes (*View → Dark theme* or the sun/moon button).

</details>

## Performance

XMLHawk is tuned to stay smooth on machines without a GPU, such as virtual
machines and remote desktops, where every pixel is drawn by the CPU:

- Only what is on screen is laid out: grid rows and outline lines outside the
  view are skipped, and the text editor only lays out the lines that change.
- Backgrounds are not painted twice: panels do not paint over the window
  background, and nested grid blocks do not repaint their parent's.
- At most 60 frames per second, and none at all while you are not using it.
- Large files (over 512 KB) are re-parsed when you pause typing, and the
  previous document is freed in the background.

Measured with software rendering (Mesa llvmpipe) on a 5,000-entry catalog
(1.6 MB), compared with version 0.4.1:

| Task | 0.4.1 | 0.5.0 |
| --- | --- | --- |
| Scrolling the grid of a 500-entry catalog (CPU per frame) | 140 ms | 2 ms |
| Typing in the text view | 150–700 ms per key, keys were lost | ~9 ms |
| Opening the text view | ~750 ms | ~150 ms |
| Entry helpers for an element with 5,000 children | 7 s | 17 ms |
| XPath `//libro[anio > 2018]/titulo` (first / next queries) | 257 ms | 99 / 32 ms |
| XSD validation | 44 ms | 27 ms |
| Dragging a 360-box schema diagram (total CPU) | 13.8 s | 3.7 s |

To measure on your own machine, start the program from a terminal with the
`XMLHAWK_PROFILE` variable set; it prints the CPU time per frame and the time of
each re-parse:

```bat
set XMLHAWK_PROFILE=1
xmlhawk.exe
```

The core has a benchmark too: `cargo run --release -p xmlhawk-core --example bench`.

## Roadmap

- [x] Grid, text and schema views
- [x] XSD validation as you type
- [x] Entry helpers and autocompletion
- [x] XPath 3.1
- [x] Sample XML generation from an XSD
- [x] XSD schema generation from an XML document
- [x] Components from `xs:include` / `xs:import` in the schema view
- [x] Identity constraints (`key`, `keyref`, `unique`)
- [x] Remote schemas (`http://`, `https://`) with a local cache
- [x] Virtualized views and software-rendering tuning for large files and virtual machines
- [ ] XSLT and XQuery
- [ ] Find and replace, document comparison
- [ ] Infer a schema from several documents at once
- [ ] Signed Windows builds and packages for Linux and macOS

## Building from source

You need stable [Rust](https://rustup.rs).

```bash
git clone https://github.com/afloresdz/XMLHawk.git
cd XMLHawk
cargo build --release
```

On Windows the executable is `target\release\xmlhawk.exe`. On Linux, start it with
`cargo run --release`.

<details>
<summary>Cross-compiling for Windows from Linux</summary>

```bash
sudo apt install gcc-mingw-w64-x86-64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

</details>

<details>
<summary>Graphics problems</summary>

XMLHawk draws with `wgpu` (Direct3D 12 or Vulkan) and switches to OpenGL on its
own when neither is available. If the window is still not drawn correctly (some
virtual machines or remote desktops), force OpenGL:

```bat
set XMLHAWK_RENDERER=glow
xmlhawk.exe
```

</details>

<details>
<summary>Publishing a release</summary>

Push a `v*` tag, or run the *Release* workflow from the *Actions* tab with the
tag name. The workflow tests the core, builds the Windows executable, starts it
on a Windows runner and publishes the release with the notes in
`docs/releases/<tag>.md`.

</details>

## Architecture

```mermaid
flowchart LR
    T["Text<br/>single source of truth"] -- "parse (roxmltree)" --> D["Document model<br/>nodes with byte ranges"]
    D --> G["Grid view"]
    D --> X["Text view"]
    D --> S["Schema diagram"]
    D --> V["Validation, XPath,<br/>entry helpers"]
    G -- "patches" --> T
    X -- "edits" --> T
```

The text is the single source of truth: after every change it is parsed again
and every node keeps its range in the text. The graphical views edit by producing
patches over those ranges, which is why formatting and comments survive.

```
crates/
  xmlhawk-core/   document model, edit patches, pretty-print, XPath, XSD model,
                  validation, entry helpers, sample generation and schema
                  inference (no UI)
  xmlhawk-app/    desktop application (egui/eframe)
samples/          samples bundled with the program (an XML catalog and its XSD)
branding/         brand guide, colors and logo files
docs/             screenshots and release notes
```

## Contributing

Bug reports, ideas and pull requests are welcome, in English or Spanish.

- Open an [issue](https://github.com/afloresdz/XMLHawk/issues) for bugs and
  feature requests; a small XML or XSD that shows the problem helps a lot.
- Before sending a pull request, run `cargo test` and
  `cargo clippy --all-targets`; [CI](.github/workflows/ci.yml) runs both on
  Windows.
- Interface text is bilingual: use `l("español", "English")` or the `tr!` macro
  from `xmlhawk_core::i18n`. Code comments are in Spanish.

## Acknowledgements

XMLHawk is built on [egui/eframe](https://github.com/emilk/egui),
[wgpu](https://github.com/gfx-rs/wgpu), [roxmltree](https://github.com/RazrFalcon/roxmltree),
[xee](https://github.com/Paligo/xee) and [xot](https://github.com/faassen/xot),
[rfd](https://github.com/PolyMeilex/rfd), [regex](https://github.com/rust-lang/regex) and
[ureq](https://github.com/algesten/ureq).
It ships the [Inter](https://rsms.me/inter/) and
[JetBrains Mono](https://www.jetbrains.com/lp/mono/) typefaces (SIL OFL 1.1) and a
selection of [Lucide](https://lucide.dev) icons (ISC); their licenses are in
[`crates/xmlhawk-app/assets/fonts/`](crates/xmlhawk-app/assets/fonts/).

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in XMLHawk by you, as defined in the Apache-2.0 license, shall be
dual licensed as above, without any additional terms or conditions.
