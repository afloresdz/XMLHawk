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
  <a href="https://github.com/afloresdz/XMLHawk/releases"><img alt="Última versión" src="https://img.shields.io/github/v/release/afloresdz/XMLHawk?include_prereleases&sort=semver&label=versi%C3%B3n&color=46E0B8&labelColor=101820"></a>
  <a href="https://github.com/afloresdz/XMLHawk/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/afloresdz/XMLHawk/actions/workflows/ci.yml/badge.svg"></a>
  <a href="#licencia"><img alt="Licencia: MIT o Apache-2.0" src="https://img.shields.io/badge/licencia-MIT%20o%20Apache--2.0-2D4864?labelColor=101820"></a>
  <a href="#descarga"><img alt="Plataforma: Windows 10 y 11" src="https://img.shields.io/badge/plataforma-Windows%2010%20%7C%2011-2D4864?labelColor=101820"></a>
  <a href="https://www.rust-lang.org"><img alt="Hecho con Rust" src="https://img.shields.io/badge/hecho%20con-Rust-2D4864?logo=rust&labelColor=101820"></a>
</p>

<p align="center">
  <a href="#descarga">Descarga</a> ·
  <a href="#funciones">Funciones</a> ·
  <a href="#primeros-pasos">Primeros pasos</a> ·
  <a href="#hoja-de-ruta">Hoja de ruta</a> ·
  <a href="#compilar">Compilar</a> ·
  <a href="#contribuir">Contribuir</a>
  <br>
  <a href="README.md">English</a> · <b>Español</b>
</p>

<picture>
  <source media="(prefers-color-scheme: light)" srcset="docs/capturas/tema-claro.png">
  <img alt="XMLHawk con un catálogo XML en la vista de cuadrícula: elementos repetidos como tablas y estructura a la izquierda" src="docs/capturas/cuadricula.png">
</picture>

XMLHawk es un editor de XML y XSD para escritorio, escrito en Rust. Muestra los
documentos como tablas anidadas y los esquemas como diagramas, valida mientras
escribes y deja que el esquema te guíe en cada cambio. Es libre, de código
abierto y un único ejecutable portable: sin instalador, sin dependencias, sin
cuentas y sin telemetría. Lo único que descarga de Internet son los esquemas que
indican tus documentos, y se puede desactivar.

> [!NOTE]
> XMLHawk está en desarrollo inicial (versiones preliminares 0.x). Las funciones
> principales ya funcionan, pero puede haber fallos. Los
> [avisos de errores y las ideas](https://github.com/afloresdz/XMLHawk/issues)
> son muy bienvenidos.

## Lo más destacado

<table>
  <tr>
    <td width="33%" valign="top">
      <h3>Vista de cuadrícula</h3>
      Los elementos repetidos se convierten en tablas editables. Los cambios
      gráficos se aplican como parches sobre el texto, así que la sangría, las
      comillas y los comentarios se conservan.
    </td>
    <td width="33%" valign="top">
      <h3>Diagramas de esquemas</h3>
      Explora los modelos de contenido XSD: secuencias, elecciones,
      cardinalidad, atributos, documentación y herencia de tipos, desplegados
      a demanda.
    </td>
    <td width="33%" valign="top">
      <h3>Validación al escribir</h3>
      Validación XSD con mensajes precisos. Los errores se marcan en la
      cuadrícula, el texto y la estructura, y se revisan tras cada cambio.
    </td>
  </tr>
  <tr>
    <td width="33%" valign="top">
      <h3>Edición guiada por el esquema</h3>
      Panel lateral y autocompletado con los elementos, atributos y valores que
      admite el esquema en cada punto, insertados en su sitio.
    </td>
    <td width="33%" valign="top">
      <h3>Genera ejemplos y esquemas</h3>
      Crea un documento de ejemplo válido a partir de un XSD, o deduce un XSD a
      partir de un XML, con tipos de datos y enumeraciones.
    </td>
    <td width="33%" valign="top">
      <h3>XPath 3.1</h3>
      Evalúa expresiones y ve los nodos encontrados resaltados en la cuadrícula
      y en el texto.
    </td>
  </tr>
</table>

## Capturas

<table>
  <tr>
    <td width="50%"><img src="docs/capturas/diagrama-esquema.png" alt="Diagrama de un esquema XSD"></td>
    <td width="50%"><img src="docs/capturas/validacion.png" alt="Error de validación marcado en la cuadrícula y en el panel"></td>
  </tr>
  <tr>
    <td align="center"><sub>Diagrama de un esquema XSD</sub></td>
    <td align="center"><sub>Validación: el error se marca en la cuadrícula y se lista abajo</sub></td>
  </tr>
  <tr>
    <td width="50%"><img src="docs/capturas/ayudantes.png" alt="Panel de ayudantes de entrada y lista desplegable en la cuadrícula"></td>
    <td width="50%"><img src="docs/capturas/generar-xsd.png" alt="Diálogo Generar esquema XSD"></td>
  </tr>
  <tr>
    <td align="center"><sub>Ayudantes de entrada: elementos, atributos y valores permitidos</sub></td>
    <td align="center"><sub>Generar un esquema XSD a partir de un documento</sub></td>
  </tr>
</table>

<details>
<summary>Vista de texto</summary>

![Vista de texto con resaltado de sintaxis](docs/capturas/texto.png)

</details>

## Descarga

| Plataforma | Estado | Dónde |
|---|---|---|
| Windows 10 / 11 (64 bits) | Versiones preliminares | [Última versión publicada](https://github.com/afloresdz/XMLHawk/releases) |
| Linux | Compilar desde el código | [Compilar](#compilar) |
| macOS | Sin probar todavía | — |

Descarga `xmlhawk-<versión>-windows-x64.exe` y ejecútalo: es portable y no
necesita DLL adicionales. Antes de publicar cada versión,
[GitHub Actions](.github/workflows/release.yml) la compila y la arranca en
Windows.

> [!TIP]
> El ejecutable aún no está firmado, así que Windows SmartScreen puede mostrar
> un aviso: elige **Más información → Ejecutar de todas formas**. Para comprobar
> la descarga, compara `Get-FileHash .\xmlhawk-<versión>-windows-x64.exe`
> (PowerShell) con el archivo `.sha256` de la versión.

## Primeros pasos

1. Abre XMLHawk. Si no le indicas ningún archivo, muestra un catálogo de ejemplo
   y su esquema para probar.
2. Abre tus archivos con **Ctrl+O**, arrastrándolos a la ventana o desde la línea
   de órdenes: `xmlhawk.exe pedidos.xml pedidos.xsd`.
3. Pulsa **F8** para validar. Un documento encuentra su esquema mediante
   `xsi:noNamespaceSchemaLocation` / `xsi:schemaLocation`; para enlazar uno, usa
   **XML → Asignar esquema…**.
4. ¿Aún no tienes esquema? **XML → Generar esquema XSD…** lo deduce del
   documento. ¿Ya lo tienes? **XML → Generar XML de ejemplo…** crea un ejemplo
   válido.

### Atajos de teclado

| Acción | Atajo |
|---|---|
| Nuevo, abrir, guardar, guardar como | Ctrl+N, Ctrl+O, Ctrl+S, Ctrl+Mayús+S |
| Cerrar pestaña | Ctrl+W |
| Deshacer, rehacer | Ctrl+Z, Ctrl+Y (o Ctrl+Mayús+Z) |
| Vista de texto, cuadrícula, esquema | Ctrl+1, Ctrl+2, Ctrl+3 |
| Comprobar buen formato | F7 |
| Validar con el esquema | F8 |
| XPath | F10 |
| Formatear con sangría | Ctrl+Mayús+F |
| Autocompletar (vista de texto) | Ctrl+Espacio |
| Zoom del diagrama | Ctrl + rueda del ratón |
| Moverse por el diagrama | Arrastrar el fondo, o arrastrar con el botón central |
| Mostrar u ocultar el panel de estructura | Ctrl+B |

## Funciones

<details open>
<summary><b>Vista de cuadrícula</b></summary>

- El documento como bloques anidados: nombre a la izquierda, contenido a la
  derecha.
- Los elementos hermanos repetidos (por ejemplo varios `<libro>`) se muestran
  como una **tabla**: una fila por elemento y una columna por atributo o hijo.
- **Doble clic** para editar valores, textos y nombres; los valores con una lista
  cerrada abren un desplegable.
- **Clic derecho** para añadir un atributo o un hijo, insertar detrás, duplicar,
  eliminar o copiar la ruta XPath.
- Los cambios se aplican como parches sobre el texto: se conservan la sangría,
  las comillas y los comentarios originales.

</details>

<details>
<summary><b>Vista de esquema (XSD)</b></summary>

- Lista de componentes globales: elementos, tipos complejos y simples, grupos y
  grupos de atributos.
- Diagrama del modelo de contenido: secuencias, elecciones, `all`, cardinalidad
  (`0..∞`), opcionales con borde discontinuo, repetibles con caja apilada,
  atributos, documentación y herencia por extensión.
- Despliegue a demanda (con detección de recursión), *Expandir todo* y zoom.
- Para moverte por el diagrama, arrastra el fondo (o arrastra con el botón
  central en cualquier sitio). Oculta el panel de estructura (**Ctrl+B**) y la
  lista de componentes (el botón sobre el diagrama) para que ocupe toda la
  ventana.
- Las anotaciones de elementos, tipos y atributos aparecen bajo cada caja, con
  sus saltos de línea (por ejemplo, una lista de códigos); al pasar el ratón por
  una caja se ve el texto completo. Los valores permitidos (enumeraciones)
  aparecen bajo el tipo de cada elemento y atributo.
- También se cargan los esquemas de `xs:include` y `xs:import` (y de
  `xs:redefine` y `xs:override`): sus componentes aparecen agrupados por
  archivo, el diagrama sigue las referencias hasta ellos e *Ir a la definición*
  abre el archivo donde está cada componente. Si falta un archivo se avisa y se
  carga el resto.

</details>

<details>
<summary><b>Validación XSD</b></summary>

- Valida con el esquema que indica el documento y carga también sus
  `xs:include` y `xs:import` locales. Si el esquema está abierto en otra
  pestaña, se usa su versión sin guardar.
- Modelos de contenido (secuencia, elección, `all`, grupos, `any`, grupos de
  sustitución), atributos obligatorios, prohibidos o inesperados, tipos simples
  predefinidos, facetas (patrón, enumeración, longitudes, rangos, dígitos),
  listas y uniones, `xsi:type`, `xsi:nil`, valores fijos e `ID`/`IDREF`.
- Restricciones de identidad: `xs:key`, `xs:unique` y `xs:keyref` (valores
  repetidos, campos de clave que faltan y referencias a claves que no existen),
  con el error marcado en el propio campo.
- **Esquemas remotos**: las ubicaciones `http://` y `https://` (y los archivos
  que incluyen con rutas relativas) se descargan en segundo plano y se guardan
  en una caché local. Al terminar la descarga se vuelve a validar solo.
  - Una vez al día se pregunta al servidor si cada esquema guardado ha cambiado
    (con una petición condicional: si no hay cambios, no se vuelve a enviar el
    archivo). Una versión nueva sustituye a la guardada y se avisa en
    *Mensajes*; sin conexión se sigue usando la copia guardada.
  - *XML → Esquemas descargados…* lista cada esquema con su última
    actualización y su última comprobación, y permite buscar actualizaciones al
    momento o vaciar la caché. *Volver a cargar los esquemas incluidos*, en la
    vista de esquema, también comprueba sus archivos remotos.
  - Las descargas se desactivan en *XML → Descargar esquemas de Internet*.
- Los mensajes dicen qué se esperaba en cada punto.
- En un XSD, F8 comprueba que todas sus referencias (tipos, grupos, elementos)
  se resuelven, también las definidas en los esquemas que incluye o importa.

</details>

<details>
<summary><b>Ayudantes de entrada</b></summary>

- **Elementos** que pueden ir dentro y detrás del seleccionado, en el orden del
  esquema. Al pulsar uno se inserta en la posición correcta, con sus atributos e
  hijos obligatorios. Se destacan los elementos obligatorios que faltan.
- **Atributos**: presentes, ausentes (los obligatorios en rojo) y su tipo.
- **Valores**: valores permitidos (enumeraciones, `true`/`false`) y facetas.
- En la vista de texto, **autocompletado** tras `<`, tras un espacio dentro de
  una etiqueta y entre las comillas de un atributo, y sangría automática al
  pulsar Intro.

</details>

<details>
<summary><b>Generar XML de ejemplo</b></summary>

- Crea un documento **válido según el esquema**: se elige el elemento raíz, si
  incluir los elementos y atributos opcionales, cuántas copias poner de los
  elementos repetibles y si rellenar los textos con datos de ejemplo.
- Los valores respetan cada tipo: enumeraciones, rangos numéricos, longitudes,
  dígitos, fechas y **patrones** (por ejemplo `97[89][0-9]{10}` para un ISBN).
- El documento nuevo se abre enlazado a su esquema y se valida al momento.

</details>

<details>
<summary><b>Generar un esquema XSD</b></summary>

- Deduce qué hijos tiene cada elemento y en qué orden (secuencia, o elección
  repetible si el orden varía), cuáles son obligatorios o se repiten, los
  atributos obligatorios, el contenido mixto, los elementos no cualificados y
  los de otros espacios de nombres (`xs:any`).
- Detecta tipos de datos (lógico, entero, decimal, fecha, hora, fecha y hora,
  URI) y convierte en **enumeración** las listas cortas de valores repetidos.
  Los códigos con ceros a la izquierda o muchas cifras (un ISBN) quedan como
  texto.
- Dos organizaciones: tipos anónimos anidados en cada elemento, o un tipo
  complejo con nombre por elemento. Si el documento está guardado, el esquema
  se puede guardar a su lado, asignárselo y validar con él en un solo paso.

</details>

<details>
<summary><b>Todo lo demás</b></summary>

- Vista de texto con resaltado de sintaxis, números de línea y errores marcados
  en su sitio, sincronizada con las demás vistas.
- **XPath 3.1**, gracias a [xee](https://github.com/Paligo/xee).
- Formateo con sangría que respeta el contenido mixto.
- Deshacer y rehacer, pestañas, arrastrar y soltar, archivos recientes.
- UTF-8 (con o sin BOM), UTF-16 e ISO-8859-1; los archivos se guardan con la
  codificación con la que se abrieron.
- Interfaz y mensajes en **español e inglés** (*Vista → Idioma*); la primera vez
  se usa el idioma del sistema.
- Tema oscuro y claro (*Vista → Tema oscuro* o el botón del sol y la luna).

</details>

## Rendimiento

XMLHawk está afinado para ir fluido en equipos sin tarjeta gráfica, como las
máquinas virtuales y los escritorios remotos, donde la CPU dibuja cada píxel:

- Solo se maqueta lo que se ve: las filas de la cuadrícula y las líneas del
  esquema que quedan fuera se saltan, y el editor de texto solo vuelve a
  maquetar las líneas que cambian.
- Los fondos no se pintan dos veces: los paneles no pintan sobre el de la
  ventana y los bloques anidados de la cuadrícula no repiten el de su bloque.
- Como mucho 60 fotogramas por segundo, y ninguno mientras no lo usas.
- Los archivos grandes (más de 512 KB) se vuelven a analizar cuando dejas de
  escribir, y el documento anterior se libera en segundo plano.

Medido con renderizado por software (Mesa llvmpipe) sobre un catálogo de 5000
entradas (1,6 MB), frente a la versión 0.4.1:

| Tarea | 0.4.1 | 0.5.0 |
| --- | --- | --- |
| Desplazar la cuadrícula de un catálogo de 500 entradas (CPU por fotograma) | 140 ms | 2 ms |
| Escribir en la vista de texto | 150–700 ms por tecla, se perdían teclas | ~9 ms |
| Abrir la vista de texto | ~750 ms | ~150 ms |
| Ayudantes de entrada de un elemento con 5000 hijos | 7 s | 17 ms |
| XPath `//libro[anio > 2018]/titulo` (primera consulta / siguientes) | 257 ms | 99 / 32 ms |
| Validación con el XSD | 44 ms | 27 ms |
| Arrastrar un diagrama de 360 cajas (CPU total) | 13,8 s | 3,7 s |

Para medirlo en tu equipo, arranca el programa desde una consola con la
variable `XMLHAWK_PROFILE`; muestra el tiempo de CPU por fotograma y lo que
tarda cada reanálisis:

```bat
set XMLHAWK_PROFILE=1
xmlhawk.exe
```

El núcleo también tiene una prueba de rendimiento:
`cargo run --release -p xmlhawk-core --example bench`.

## Hoja de ruta

- [x] Vistas de cuadrícula, texto y esquema
- [x] Validación XSD al escribir
- [x] Ayudantes de entrada y autocompletado
- [x] XPath 3.1
- [x] Generar XML de ejemplo a partir de un XSD
- [x] Generar un esquema XSD a partir de un documento XML
- [x] Componentes de `xs:include` / `xs:import` en la vista de esquema
- [x] Restricciones de identidad (`key`, `keyref`, `unique`)
- [x] Esquemas remotos (`http://`, `https://`) con caché local
- [x] Vistas virtualizadas y ajustes de renderizado por software para archivos grandes y máquinas virtuales
- [ ] XSLT y XQuery
- [ ] Buscar y reemplazar, comparar documentos
- [ ] Deducir un esquema a partir de varios documentos a la vez
- [ ] Ejecutables firmados para Windows y paquetes para Linux y macOS

## Compilar

Necesitas [Rust](https://rustup.rs) estable.

```bash
git clone https://github.com/afloresdz/XMLHawk.git
cd XMLHawk
cargo build --release
```

En Windows el ejecutable queda en `target\release\xmlhawk.exe`. En Linux, arráncalo
con `cargo run --release`.

<details>
<summary>Compilar para Windows desde Linux</summary>

```bash
sudo apt install gcc-mingw-w64-x86-64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

</details>

<details>
<summary>Problemas con la tarjeta gráfica</summary>

XMLHawk dibuja con `wgpu` (Direct3D 12 o Vulkan) y pasa solo a OpenGL cuando no
hay ninguno de los dos. Si aun así la ventana no se dibuja bien (algunas máquinas
virtuales o escritorios remotos), fuerza OpenGL:

```bat
set XMLHAWK_RENDERER=glow
xmlhawk.exe
```

</details>

<details>
<summary>Publicar una versión</summary>

Sube una etiqueta `v*`, o ejecuta el flujo *Release* desde la pestaña *Actions*
indicando la etiqueta. El flujo prueba el núcleo, compila el ejecutable de
Windows, lo arranca en un Windows de GitHub Actions y publica la versión con las
notas de `docs/releases/<etiqueta>.md`.

</details>

## Arquitectura

```mermaid
flowchart LR
    T["Texto<br/>única fuente de verdad"] -- "análisis (roxmltree)" --> D["Modelo del documento<br/>nodos con su rango en el texto"]
    D --> G["Cuadrícula"]
    D --> X["Vista de texto"]
    D --> S["Diagrama del esquema"]
    D --> V["Validación, XPath,<br/>ayudantes"]
    G -- "parches" --> T
    X -- "ediciones" --> T
```

El texto es la única fuente de verdad: tras cada cambio se vuelve a analizar y
cada nodo conserva su rango en el texto. Las vistas gráficas editan generando
parches sobre esos rangos, y por eso se conservan el formato y los comentarios.

```
crates/
  xmlhawk-core/   modelo del documento, parches de edición, formateo, XPath,
                  modelo XSD, validación, ayudantes de entrada, generación de
                  ejemplos e inferencia de esquemas (sin interfaz)
  xmlhawk-app/    aplicación de escritorio (egui/eframe)
samples/          ejemplos incluidos en el programa (catálogo XML y su XSD)
branding/         guía de marca, colores y archivos del logotipo
docs/             capturas y notas de versión
```

## Contribuir

Los avisos de errores, las ideas y los pull requests son bienvenidos, en español
o en inglés.

- Abre un [issue](https://github.com/afloresdz/XMLHawk/issues) para errores y
  peticiones; un XML o XSD pequeño que muestre el problema ayuda mucho.
- Antes de enviar un pull request, ejecuta `cargo test` y
  `cargo clippy --all-targets`; la [CI](.github/workflows/ci.yml) ejecuta ambos
  en Windows.
- Los textos de la interfaz son bilingües: usa `l("español", "English")` o la
  macro `tr!` de `xmlhawk_core::i18n`. Los comentarios del código están en
  español.

## Agradecimientos

XMLHawk se apoya en [egui/eframe](https://github.com/emilk/egui),
[wgpu](https://github.com/gfx-rs/wgpu), [roxmltree](https://github.com/RazrFalcon/roxmltree),
[xee](https://github.com/Paligo/xee) y [xot](https://github.com/faassen/xot),
[rfd](https://github.com/PolyMeilex/rfd), [regex](https://github.com/rust-lang/regex) y
[ureq](https://github.com/algesten/ureq).
Incluye las tipografías [Inter](https://rsms.me/inter/) y
[JetBrains Mono](https://www.jetbrains.com/lp/mono/) (SIL OFL 1.1) y una selección
de iconos de [Lucide](https://lucide.dev) (ISC); sus licencias están en
[`crates/xmlhawk-app/assets/fonts/`](crates/xmlhawk-app/assets/fonts/).

## Licencia

Se distribuye bajo cualquiera de estas licencias, a tu elección:

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- Licencia MIT ([LICENSE-MIT](LICENSE-MIT))

Salvo que indiques lo contrario, cualquier contribución que envíes para su
inclusión en XMLHawk, tal como la define la licencia Apache-2.0, se distribuirá
con esta doble licencia, sin términos ni condiciones adicionales.
