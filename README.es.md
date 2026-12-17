# XMLHawk

[English](README.md) | **Español**

**Structure without limits.** — *The open-source XML workbench.*

XMLHawk es un editor XML de escritorio escrito en Rust. Su objetivo es ofrecer una
alternativa libre a los editores XML comerciales con vista gráfica: ver y editar
documentos como tablas anidadas y explorar esquemas XSD como diagramas.

> Proyecto en fase inicial (MVP).

## Descarga

Windows 10/11 (64 bits): descarga `xmlhawk-…-windows-x64.exe` de la
[última versión publicada](https://github.com/afloresdz/XMLHawk/releases). Es
portable: sin instalador ni DLL adicionales. SmartScreen puede avisar porque el
archivo no está firmado (*Más información → Ejecutar de todas formas*).

![Vista de cuadrícula](docs/capturas/cuadricula.png)

![Diagrama de un esquema XSD](docs/capturas/diagrama-esquema.png)

![Validación con el esquema: error marcado en la tabla y en el panel](docs/capturas/validacion.png)

![Ayudantes de entrada: elementos, atributos y valores permitidos; desplegable en la cuadrícula](docs/capturas/ayudantes.png)

<details>
<summary>Más capturas: vista de texto y tema claro</summary>

![Vista de texto](docs/capturas/texto.png)

![Tema claro](docs/capturas/tema-claro.png)

</details>

## Qué hace ya

**Vista de cuadrícula**
- El documento como bloques anidados: nombre a la izquierda, contenido a la derecha.
- Los elementos hermanos repetidos (p. ej. varios `<libro>`) se muestran como una
  **tabla**: una fila por elemento y una columna por atributo o hijo.
- **Doble clic** para editar valores, textos y nombres.
- **Clic derecho**: añadir atributo, añadir hijo, insertar detrás, duplicar,
  eliminar, copiar XPath.
- Las ediciones se aplican como parches sobre el texto: se respetan la sangría,
  las comillas y los comentarios del archivo original.

**Vista de esquema (XSD)**
- Lista de componentes globales: elementos, tipos complejos y simples, grupos y
  grupos de atributos.
- Diagrama del modelo de contenido: secuencias, elecciones, `all`, cardinalidad
  (`0..∞`), opcionales con borde discontinuo, repetibles con caja apilada,
  atributos, documentación y herencia por extensión.
- Expansión bajo demanda (con detección de recursión), «Expandir todo» y zoom
  (Ctrl + rueda).

**Validación XSD (F8)**
- Valida el documento contra el esquema que indica (`xsi:noNamespaceSchemaLocation`
  o `xsi:schemaLocation`), cargando también sus `xs:include` y `xs:import` locales.
- *XML → Asignar esquema…* elige un XSD y añade el atributo `xsi` al documento.
- Modelos de contenido (secuencia, elección, `all`, grupos, `any`, grupos de
  sustitución), atributos obligatorios/prohibidos/no permitidos, tipos simples
  predefinidos, facetas (patrón, enumeración, longitudes, rangos, dígitos),
  listas y uniones, `xsi:type`, `xsi:nil`, valores fijos e `ID`/`IDREF`.
- Mensajes que dicen qué se esperaba en cada punto.
- Los errores se marcan en la cuadrícula, en el texto y en el árbol, y se
  **revalida al editar**.
- En un XSD, F8 comprueba que todas sus referencias (tipos, grupos, elementos)
  se resuelven.
- Si un esquema está abierto en otra pestaña, se usa su versión sin guardar.

**Ayudantes de entrada**
- Panel lateral con lo que el esquema permite para el elemento seleccionado:
  - **Elementos** que pueden ir dentro y detrás, en el orden del esquema. Al
    pulsar uno se inserta **en la posición correcta** y **con sus atributos e
    hijos obligatorios**. Los obligatorios que faltan se destacan.
  - **Atributos**: los que tiene, los que faltan (los obligatorios en rojo) y su
    tipo; un clic los añade.
  - **Valores**: los permitidos (enumeraciones, `true`/`false`) y las facetas.
- En la cuadrícula, al editar un valor con lista cerrada se abre un **desplegable**.
- En la vista de texto, **autocompletado** tras `<`, tras un espacio dentro de una
  etiqueta y dentro de las comillas de un atributo (o con Ctrl+Espacio):
  elementos válidos en el cursor, atributos y valores. ↑/↓ para elegir, Intro o
  Tab para aceptar.
- **Sangría automática** al pulsar Intro en la vista de texto.
- El esquema se carga nada más abrir el documento.

**Generar XML de ejemplo**
- *XML → Generar XML de ejemplo…* (o el botón de la vista de esquema) crea un
  documento **válido según el esquema**: se elige el elemento raíz, si incluir
  los elementos y atributos opcionales, cuántas copias poner de los elementos
  repetibles y si rellenar los textos con datos de ejemplo.
- Los valores respetan cada tipo: enumeraciones, rangos numéricos, longitudes,
  dígitos, fechas y **patrones** (p. ej. `97[89][0-9]{10}` para un ISBN). En
  las elecciones se alternan opciones para que el ejemplo sea variado, y los
  tipos recursivos se cortan.
- El documento nuevo se abre enlazado a su esquema y se valida al momento.

**Generar un esquema XSD**
- *XML → Generar esquema XSD…* deduce un esquema a partir del documento abierto:
  qué hijos tiene cada elemento y en qué orden (secuencia, o elección repetible
  si el orden varía), cuáles son obligatorios o se repiten, los atributos
  (obligatorios si aparecen siempre), el contenido mixto y los elementos de
  otros espacios de nombres (`xs:any`).
- Detecta tipos de datos (lógico, entero, decimal, fecha, hora, fecha y hora,
  URI) y convierte en **enumeración** las listas cortas de valores repetidos.
  Los códigos con ceros a la izquierda o muchas cifras (un ISBN) quedan como
  texto.
- Dos organizaciones: tipos anónimos anidados en cada elemento, o un tipo
  complejo con nombre por elemento. Si el documento está guardado, el esquema
  se puede guardar a su lado y asignárselo en un solo paso, y el documento se
  valida con él.

**Vista de texto**
- Resaltado de sintaxis, números de línea y marca del error en su posición.
- Sincronizada con las demás vistas: al seleccionar un nodo se salta a su etiqueta.

**Además**
- Interfaz y mensajes en **español e inglés** (*Vista → Idioma*); la primera
  vez se usa el idioma del sistema.
- Comprobación de buen formato (F7).
- **XPath 3.1** (motor [xee](https://github.com/Paligo/xee)) con resaltado de
  resultados en la cuadrícula y en el texto.
- Formatear con sangría (Ctrl+Mayús+F) sin tocar el contenido mixto.
- Deshacer/rehacer, varias pestañas, arrastrar y soltar archivos, archivos recientes.
- Codificaciones UTF-8 (con o sin BOM), UTF-16 e ISO-8859-1; se guarda en la
  misma codificación con la que se abrió.
- Abrir el esquema asignado (`xsi:noNamespaceSchemaLocation` / `xsi:schemaLocation`).

**Identidad visual**
- Tema oscuro (por defecto) y claro, con la paleta de la marca; se cambia con el
  botón del sol/luna o en *Vista → Tema oscuro*.
- Inter para la interfaz, JetBrains Mono para el editor e iconos de Lucide.
- Guía de marca en [`branding/BRAND.md`](branding/BRAND.md).

## Hoja de ruta

1. Mostrar en el diagrama los componentes de `xs:include` / `xs:import`.
2. Validación: restricciones de identidad (`key`, `keyref`, `unique`) y esquemas
   remotos (`http://`).
3. XSLT y XQuery (xee para XSLT 3.0 cuando madure; Saxon como motor externo opcional).
4. Buscar y reemplazar, comparar documentos, vista de cuadrícula virtualizada
   para archivos muy grandes.
5. Inferir un esquema a partir de varios documentos a la vez.

## Compilar

Requiere [Rust](https://rustup.rs) estable.

### En Windows

```bash
cargo build --release
```

El ejecutable queda en `target\release\xmlhawk.exe`. No necesita instalación ni
DLL adicionales.

### Desde Linux para Windows (compilación cruzada)

```bash
sudo apt install gcc-mingw-w64-x86-64
rustup target add x86_64-pc-windows-gnu
cargo build --release --target x86_64-pc-windows-gnu
```

### En Linux

```bash
cargo run --release
```

### Problemas con la tarjeta gráfica

XMLHawk usa `wgpu` (DirectX 12 / Vulkan) y pasa solo a OpenGL cuando no hay
ninguno de los dos. Si aun así la ventana no se dibuja bien (por ejemplo en
algunas máquinas virtuales o escritorios remotos), se puede forzar OpenGL:

```bash
set XMLHAWK_RENDERER=glow
xmlhawk.exe
```

### Publicar una versión

Para publicar una versión, sube una etiqueta `v*` (por ejemplo
`git tag v0.1.0 && git push origin v0.1.0`) o ejecuta el flujo *Release* desde la
pestaña *Actions* indicando la etiqueta. El flujo prueba el núcleo, compila el
ejecutable de Windows, lo arranca en un Windows de GitHub Actions y publica la
versión con las notas de `docs/releases/<etiqueta>.md`.

## Estructura

```
crates/
  xmlhawk-core/   modelo del documento con posiciones, ediciones como parches,
               formateo, XPath, modelo de esquemas XSD, validación, ayudantes
               de entrada, generación de ejemplos e inferencia de esquemas
               (sin interfaz)
  xmlhawk-app/    aplicación de escritorio (egui/eframe)
samples/       ejemplos incluidos en el programa (catálogo XML y su XSD)
```

El texto es la única fuente de verdad: tras cada cambio se vuelve a analizar
(con `roxmltree`) y cada nodo guarda su rango en el texto. Las vistas gráficas
editan generando parches sobre esos rangos.

## Pruebas

```bash
cargo test
```

## Licencia

MIT o Apache-2.0, a elección.

Incluye las tipografías Inter (SIL OFL 1.1) y JetBrains Mono, y una selección
de iconos de Lucide (ISC). Sus licencias están en
`crates/xmlhawk-app/assets/fonts/`.
