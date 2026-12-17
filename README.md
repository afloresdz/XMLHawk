# XMLHawk

**English** | [Español](README.es.md)

**Structure without limits.** — *The open-source XML workbench.*

XMLHawk is a desktop XML editor written in Rust. It aims to be a free, open-source
alternative to commercial graphical XML editors: view and edit documents as nested
tables and explore XSD schemas as diagrams.

> Early-stage project (MVP).

## Download

Windows 10/11 (64-bit): get `xmlhawk-…-windows-x64.exe` from the
[latest release](https://github.com/afloresdz/XMLHawk/releases). It is portable:
no installer and no extra DLLs. Windows SmartScreen may warn because the file is
not signed (*More info → Run anyway*).

![Grid view](docs/screenshots/grid.png)

![XSD schema diagram](docs/screenshots/schema-diagram.png)

![Schema validation: the error is marked in the table and listed in the panel](docs/screenshots/validation.png)

![Entry helpers: allowed elements, attributes and values; drop-down list in the grid](docs/screenshots/entry-helpers.png)

<details>
<summary>More screenshots: text view and light theme</summary>

![Text view](docs/screenshots/text.png)

![Light theme](docs/screenshots/light-theme.png)

</details>

## Features

**Grid view**
- The document as nested blocks: name on the left, content on the right.
- Repeated sibling elements (e.g. several `<book>`) are shown as a **table**: one
  row per element and one column per attribute or child.
- **Double-click** to edit values, text and names.
- **Right-click**: add attribute, add child, insert after, duplicate, delete,
  copy XPath.
- Edits are applied as patches to the text: the original indentation, quotes and
  comments are preserved.

**Schema view (XSD)**
- List of global components: elements, complex and simple types, groups and
  attribute groups.
- Content model diagram: sequences, choices, `all`, cardinality (`0..∞`),
  optional items with a dashed border, repeatable items with a stacked box,
  attributes, documentation and inheritance by extension.
- On-demand expansion (with recursion detection), "Expand all" and zoom
  (Ctrl + wheel).

**XSD validation (F8)**
- Validates the document against the schema it references
  (`xsi:noNamespaceSchemaLocation` or `xsi:schemaLocation`), also loading its
  local `xs:include` and `xs:import`.
- *XML → Assign schema…* picks an XSD and adds the `xsi` attribute to the document.
- Content models (sequence, choice, `all`, groups, `any`, substitution groups),
  required/prohibited/unexpected attributes, built-in simple types, facets
  (pattern, enumeration, lengths, ranges, digits), lists and unions, `xsi:type`,
  `xsi:nil`, fixed values and `ID`/`IDREF`.
- Messages that say what was expected at each point.
- Errors are marked in the grid, the text and the outline, and the document is
  **revalidated as you edit**.
- In an XSD, F8 checks that all its references (types, groups, elements) resolve.
- If a schema is open in another tab, its unsaved version is used.

**Entry helpers**
- Side panel with what the schema allows for the selected element:
  - **Elements** that can go inside and after it, in schema order. Clicking one
    inserts it **at the right position** and **with its required attributes and
    children**. Missing required elements are highlighted.
  - **Attributes**: present, missing (required ones in red) and their type;
    click to add.
  - **Values**: allowed values (enumerations, `true`/`false`) and facets.
- In the grid, editing a value with a closed list opens a **drop-down list**.
- In the text view, **autocompletion** after `<`, after a space inside a tag and
  inside attribute quotes (or with Ctrl+Space): elements valid at the cursor,
  attributes and values. ↑/↓ to choose, Enter or Tab to accept.
- **Automatic indentation** when pressing Enter in the text view.
- The schema is loaded as soon as the document is opened.

**Sample XML generation**
- *XML → Generate sample XML…* (or the button in the schema view) creates a
  document that is **valid for the schema**: choose the root element, whether
  to include optional elements and attributes, how many copies of repeatable
  elements, and whether to fill text with sample data.
- Values follow each type: enumerations, numeric ranges, lengths, digits, dates
  and **patterns** (e.g. `97[89][0-9]{10}` for an ISBN). Choices alternate
  options so the sample shows variety; recursive types are cut off.
- The new document opens linked to its schema and is validated right away.

**XSD schema generation**
- *XML → Generate XSD schema…* infers a schema from the open document: which
  children each element has and in what order (a sequence, or a repeatable
  choice when the order varies), which are required or repeated, attributes
  (required when always present), mixed content and other namespaces
  (`xs:any`).
- Detects data types (boolean, integer, decimal, date, time, date-time, URI)
  and turns short lists of repeated values into **enumerations**. Codes with
  leading zeros or long digit strings (an ISBN) stay as text.
- Two layouts: anonymous types nested in each element, or one named complex type
  per element. If the document is saved, the schema can be saved next to it and
  assigned in one step, and the document is validated against it.

**Text view**
- Syntax highlighting, line numbers and the error marked at its position.
- In sync with the other views: selecting a node jumps to its tag.

**Also**
- User interface and messages in **English and Spanish** (*View → Language*);
  the system language is used the first time.
- Well-formedness check (F7).
- **XPath 3.1** (powered by [xee](https://github.com/Paligo/xee)) with results
  highlighted in the grid and in the text.
- Pretty-print (Ctrl+Shift+F) without touching mixed content.
- Undo/redo, multiple tabs, drag and drop, recent files.
- UTF-8 (with or without BOM), UTF-16 and ISO-8859-1 encodings; files are saved
  in the encoding they were opened with.
- Open the assigned schema (`xsi:noNamespaceSchemaLocation` / `xsi:schemaLocation`).

**Visual identity**
- Dark (default) and light themes with the brand palette; switch with the
  sun/moon button or *View → Dark theme*.
- Inter for the interface, JetBrains Mono for the editor and Lucide icons.
- Brand guide in [`branding/BRAND.md`](branding/BRAND.md) (in Spanish).

## Roadmap

1. Show `xs:include` / `xs:import` components in the diagram.
2. Validation: identity constraints (`key`, `keyref`, `unique`) and remote
   schemas (`http://`).
3. XSLT and XQuery (xee for XSLT 3.0 once it matures; Saxon as an optional
   external engine).
4. Find and replace, document comparison, virtualized grid view for very large files.
5. Infer a schema from several documents at once.

## Building

Requires stable [Rust](https://rustup.rs).

### On Windows

```bash
cargo build --release
```

The executable is `target\release\xmlhawk.exe`. It needs no installation and no
extra DLLs.

### From Linux to Windows (cross-compiling)

```bash
sudo apt install gcc-mingw-w64-x86-64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

### On Linux

```bash
cargo run --release
```

### Graphics problems

XMLHawk uses `wgpu` (DirectX 12 / Vulkan) and switches to OpenGL on its own when
neither is available. If the window is still not drawn correctly (for example in
some virtual machines or remote desktops), you can force OpenGL:

```bash
set XMLHAWK_RENDERER=glow
xmlhawk.exe
```

### Publishing a release

Pushing a `v*` tag (for example `git tag v0.1.0 && git push origin v0.1.0`), or
running the *Release* workflow from the *Actions* tab with a tag name, publishes a
version. The workflow tests the core, builds the Windows executable, starts it on
a Windows runner and publishes the release with the notes in
`docs/releases/<tag>.md`.

## Project layout

```
crates/
  xmlhawk-core/   document model with positions, edits as patches, pretty-print,
                  XPath, XSD schema model, validation, entry helpers,
                  sample generation and schema inference (no UI)
  xmlhawk-app/    desktop application (egui/eframe)
samples/          samples bundled with the program (an XML catalog and its XSD)
```

The text is the single source of truth: after every change it is parsed again
(with `roxmltree`) and every node keeps its range in the text. The graphical
views edit by producing patches over those ranges.

## Tests

```bash
cargo test
```

## License

MIT or Apache-2.0, at your option.

Includes the Inter (SIL OFL 1.1) and JetBrains Mono typefaces and a selection of
Lucide icons (ISC). Their licenses are in `crates/xmlhawk-app/assets/fonts/`.
