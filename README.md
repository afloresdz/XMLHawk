# XMLHawk — editor XML gráfico

XMLHawk es un editor XML de escritorio escrito en Rust. Su objetivo es ofrecer una
alternativa libre a los editores XML comerciales con vista gráfica: ver y editar
documentos como tablas anidadas y explorar esquemas XSD como diagramas.

> Proyecto en fase inicial (MVP).

![Cuadrícula con resultados de XPath](docs/capturas/cuadricula-xpath.png)

![Diagrama de un esquema XSD](docs/capturas/diagrama-esquema.png)

![Vista de texto con un error de formato](docs/capturas/texto-error.png)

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

**Vista de texto**
- Resaltado de sintaxis, números de línea y marca del error en su posición.
- Sincronizada con las demás vistas: al seleccionar un nodo se salta a su etiqueta.

**Además**
- Comprobación de buen formato (F7) con mensajes en castellano.
- **XPath 3.1** (motor [xee](https://github.com/Paligo/xee)) con resaltado de
  resultados en la cuadrícula y en el texto.
- Formatear con sangría (Ctrl+Mayús+F) sin tocar el contenido mixto.
- Deshacer/rehacer, varias pestañas, arrastrar y soltar archivos, archivos recientes.
- Codificaciones UTF-8 (con o sin BOM), UTF-16 e ISO-8859-1; se guarda en la
  misma codificación con la que se abrió.
- Abrir el esquema asignado (`xsi:noNamespaceSchemaLocation` / `xsi:schemaLocation`).

## Hoja de ruta

1. **Validación XSD** (F8) usando el modelo de esquema que ya se construye para el
   diagrama, con errores enlazados al nodo.
2. Ayudantes de entrada: sugerir elementos y atributos válidos según el esquema.
3. Cargar `xs:include` / `xs:import` en el diagrama.
4. XSLT y XQuery (xee para XSLT 3.0 cuando madure; Saxon como motor externo opcional).
5. Buscar y reemplazar, comparar documentos, vista de cuadrícula virtualizada
   para archivos muy grandes.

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

XMLHawk usa `wgpu` (DirectX 12 / Vulkan). Si la ventana no se dibuja bien (por
ejemplo en algunas máquinas virtuales o escritorios remotos), se puede forzar
OpenGL:

```bash
set XMLHAWK_RENDERER=glow
xmlhawk.exe
```

## Estructura

```
crates/
  xmlhawk-core/   modelo del documento con posiciones, ediciones como parches,
               formateo, XPath y modelo de esquemas XSD (sin interfaz)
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
