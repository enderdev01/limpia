<p align="center">
  <img src="docs/images/banner.png" alt="Limpia: limpiador de disco nativo para macOS que solo borra lo que tus herramientas pueden volver a generar" width="100%">
</p>

<p align="center">
  <a href="https://github.com/enderdev01/limpia/releases/latest"><img src="https://img.shields.io/github/v/release/enderdev01/limpia?style=flat-square&color=111111&label=release" alt="Release"></a>
  <img src="https://img.shields.io/badge/macOS-12%2B-111111?style=flat-square" alt="macOS 12+">
  <a href="LICENSE"><img src="https://img.shields.io/badge/licencia-MIT-111111?style=flat-square" alt="Licencia MIT"></a>
</p>

<p align="center">
  <a href="README.md">English</a> · <b>Español</b>
</p>

<p align="center">
  <a href="https://github.com/enderdev01/limpia/releases/latest"><b>Descargar</b></a> ·
  <a href="https://enderdev01.github.io/limpia/">Sitio web</a> ·
  <a href="#qué-hace">Qué hace</a> ·
  <a href="#instalación">Instalación</a> ·
  <a href="#cómo-decide-qué-es-seguro">Seguridad</a> ·
  <a href="#privacidad">Privacidad</a> ·
  <a href="#compilar-desde-el-código">Compilar desde el código</a>
</p>

Limpia mide todo tu disco, muestra en qué se va el espacio y lo libera sin tocar tu trabajo. Solo borra para siempre lo que una herramienta puede volver a generar: carpetas de compilación de proyectos que no tocas hace tiempo, cachés de gestores de paquetes, cachés de apps y registros. Todo lo demás que elijas va a la Papelera, y tu sistema, tus llaves y tus datos personales ni siquiera se pueden seleccionar.

Es una app nativa escrita en Rust que sigue tu apariencia clara u oscura y tu color de acento. Funciona solo en tu Mac: no tiene código de red, así que no envía nada a ningún sitio.

## Qué hace

### Inicio

Una tarjeta por disco (espacio libre y barra de uso), una tarjeta para **Desarrollo** y otra para **Basura** con lo que está listo para limpiar, y un mapa de todo el disco donde cada bloque es una carpeta, de tamaño proporcional a lo que ocupa. Se guarda el último análisis del disco de arranque, así que la app abre al instante mientras hace uno nuevo. Con acceso total al disco, uno de hace menos de 10 minutos se usa tal cual, salvo que hayas limpiado algo desde entonces; **Volver a analizar** siempre mide de nuevo.

<p align="center">
  <img src="docs/images/inicio.png" alt="Pantalla Inicio: tarjetas de discos, totales para limpiar y un mapa del disco" width="100%">
</p>

### Explorar

Recorre cualquier carpeta como en el Finder, con atrás, adelante y ruta. Cada carpeta muestra una lista ordenada por tamaño y un mapa. Los bloques rayados son carpetas que se pueden volver a generar. Con clic derecho en una fila o un bloque puedes abrirla, mostrarla en el Finder, copiar su ruta, limpiar lo que se vuelve a generar (la carpeta misma, o todas las carpetas de compilación dentro de un proyecto) o moverla a la Papelera. Las carpetas protegidas dicen por qué no se pueden mover a la Papelera.

<p align="center">
  <img src="docs/images/explorar.png" alt="Pantalla Explorar: lista de una carpeta junto a su mapa, con bloques rayados para lo que se puede volver a generar" width="100%">
</p>

### Desarrollo

Lo que tus herramientas de desarrollo vuelven a generar solas. Cada fila dice cómo se recupera.

- **Carpetas de compilación en proyectos sin tocar**, agrupadas por herramienta: `node_modules`, `.next` y similares, `target` (Cargo, Maven), `Library` de Unity, `bin` y `obj` de .NET, `build` de Gradle y de Flutter, `Pods` de CocoaPods, `.venv` de Python, `vendor` de PHP, cachés de Godot y de Unreal. Solo se marcan los proyectos sin tocar hace 2 meses; puedes cambiarlo a 1 mes.
- **Cachés de herramientas**: npm, npx, pnpm, Yarn, Bun, Gradle, Cargo, uv, pip, Go, Homebrew, CocoaPods, Electron, node-gyp y DerivedData de Xcode. El soporte de dispositivos de Xcode y los navegadores de Playwright aparecen, pero no se marcan.
- **Simuladores de iOS** de más de 100 MB, que se borran con `xcrun simctl erase` (el simulador sigue ahí, sin las apps que instalaste en él). No se marcan, y solo se pueden limpiar apagados.
- **Docker**: imágenes que ningún contenedor usa y la caché de compilación. Los volúmenes nunca se tocan. No se marca.

Un proyecto cuenta como activo si cambió cualquiera de sus archivos o si su repositorio Git recibió un commit o un cambio de rama. Lo que se compila y `.git` no cuentan. En un repositorio con varios proyectos, tocar cualquier parte los mantiene activos a todos.

<p align="center">
  <img src="docs/images/desarrollo.png" alt="Pantalla Desarrollo: carpetas de compilación agrupadas por herramienta, con el tiempo que lleva cada proyecto sin tocar" width="100%">
</p>

### Basura

- **Cachés de apps**, separadas por app: `~/Library/Caches`, las cachés dentro de los contenedores de las apps aisladas y las que las apps de Chromium y Electron guardan dentro de Application Support. Las cachés de Apple se saltan. Una app abierta queda bloqueada hasta que la cierres.
- **Registros** en `~/Library/Logs`.
- **Cookies** de Chrome, Brave, Edge, Firefox y Safari. Nunca se marcan: borrarlas cierra tu sesión en todas las páginas y casi no libera espacio.
- **Instaladores descargados**: archivos `.dmg`, `.pkg` e `.iso` en tu carpeta personal y en Descargas. Van a la Papelera. No se marcan.
- **Vaciar la Papelera**. No se marca.

<p align="center">
  <img src="docs/images/basura.png" alt="Pantalla Basura: cachés de apps separadas por app, registros e instaladores" width="100%">
</p>

### Recursos

CPU y memoria de cada app, ahora y en total desde que se abrió, con los procesos ayudantes contados dentro de su app. Las tarjetas de arriba muestran la memoria y el swap, la carga de CPU y cuántas apps hay abiertas. Filtra por apps abiertas o en segundo plano y ordena por CPU total, memoria o CPU ahora. Con clic derecho puedes salir de una app (se le pide como su propio «Salir», así que puede preguntarte si guardar) o mostrarla en el Finder. Solo aparecen los procesos de tu cuenta.

## Instalación

**Requisitos:** macOS 12 o posterior en un Mac con Apple Silicon. En un Mac con Intel, [compila desde el código](#compilar-desde-el-código).

1. **[Descarga el DMG](https://github.com/enderdev01/limpia/releases/latest)** (`Limpia-X.Y.Z.dmg`) y arrastra *Limpia* a Aplicaciones. Para comprobar la descarga, compara `shasum -a 256 Limpia-X.Y.Z.dmg` con el archivo `.sha256` que la acompaña en la versión publicada.
2. Ábrela. La app tiene firma ad hoc y **no está notarizada**, así que macOS bloquea la primera apertura:
   - macOS 15 y posterior: intenta abrirla, ve a **Ajustes del Sistema → Privacidad y seguridad**, baja hasta *Seguridad*, pulsa **Abrir igualmente** (*Open Anyway*) y confirma.
   - macOS 12 a 14: haz clic derecho en *Limpia* dentro de Aplicaciones, elige **Abrir** y confirma. **Abrir igualmente** también funciona.
3. La primera vez, Limpia pide **Acceso total al disco**. **Abrir Ajustes del Sistema** abre el panel correcto; activa Limpia y vuelve a abrirla. Sin ese permiso, macOS pregunta carpeta por carpeta (Escritorio, Documentos, Descargas, discos externos) y algunas, como la Papelera, no se pueden medir. **Analizar sin permiso** analiza con lo que macOS deje.

## Cómo decide qué es seguro

Todas las reglas están en [`src/rules.rs`](src/rules.rs), y [`src/clean.rs`](src/clean.rs) es el único archivo que borra algo.

**Borrar para siempre necesita prueba.** Una carpeta de compilación solo se ofrece si a su lado está el archivo que demuestra qué herramienta la creó. Una carpeta `target` sin un `Cargo.toml` o un `pom.xml` al lado no se toca.

| Carpeta | Necesita a su lado | Se recupera con |
|---|---|---|
| `node_modules` | `package.json` | `npm install` |
| `.next`, `.nuxt`, `.svelte-kit`, `.turbo`, `.parcel-cache`, `.angular`, `.astro` | `package.json` | la próxima compilación de la web |
| `target` | `Cargo.toml` o `pom.xml` | `cargo build` o `mvn package` |
| `Library` (Unity) | `ProjectSettings/ProjectVersion.txt` | abrir el proyecto en Unity |
| `bin`, `obj` (.NET) | `obj/project.assets.json` | `dotnet build` |
| `build`, `.gradle` | `build.gradle` o `build.gradle.kts` | `gradle build` |
| `.dart_tool`, `build` (Flutter) | `pubspec.yaml` | `flutter pub get` |
| `Pods` | `Podfile.lock` | `pod install` |
| `.venv`, `venv` | `requirements.txt`, `pyproject.toml` o `Pipfile` | `pip install` |
| `vendor` (PHP) | `composer.lock` | `composer install` |
| `.godot` | `project.godot` | abrir el proyecto en Godot |
| `Intermediate`, `DerivedDataCache` (Unreal) | un archivo `*.uproject` | abrir el proyecto en Unreal |

Los proyectos se buscan solo en las carpetas visibles de tu carpeta personal, nunca dentro de `Library`, de carpetas ocultas ni de paquetes `.app`. Lo que está bajo `wp-content` se salta, porque los plugins y temas de WordPress se instalan con sus dependencias dentro.

**Se comprueba dos veces.** Las mismas reglas que proponen algo se vuelven a aplicar justo antes de borrarlo. Si la carpeta cambió desde el análisis, o un enlace simbólico ahora apunta a otro sitio, Limpia no la borra y te pide volver a analizar.

**Nunca sigue enlaces simbólicos.** Una ruta que pasa por un enlace simbólico nunca se borra para siempre. Si una carpeta borrada contiene un enlace, solo se quita el enlace, nunca aquello a lo que apunta.

**Nada en uso.** Si un programa abierto trabaja dentro de un proyecto, o su orden menciona la carpeta, el elemento muestra un aviso y no se marca. Justo antes de limpiar, Limpia vuelve a mirar las carpetas de trabajo de todos los procesos y se salta cualquier proyecto que haya empezado a usarse. Un `node_modules` sin lockfile tampoco se marca, porque reinstalar podría traer otras versiones. Las cachés de apps abiertas quedan bloqueadas hasta que las cierres.

**Todo lo demás va a la Papelera.** Los instaladores y lo que elijas en Explorar se mueven a la Papelera, así que puedes recuperarlos. Algunas cosas ni siquiera se pueden mover ahí:

- tu carpeta personal y cualquier carpeta que la contenga, y lo que se alcance a través de un enlace simbólico
- todo lo que está fuera de tu carpeta personal, salvo las apps de `/Applications` y los archivos de discos externos
- las carpetas estándar en sí (Escritorio, Documentos, Descargas, Library, Películas, Música, Imágenes, Público, Aplicaciones) y las carpetas que están directamente dentro de `~/Library`
- `~/.ssh`, `~/.gnupg`, `~/.aws` y `~/.kube`
- los datos que macOS no puede recuperar dentro de `~/Library`: llaveros, iCloud Drive, CloudStorage, Mail, Mensajes, cuentas, calendarios, preferencias, Safari, Group Containers y Wallet (Passes)

**Confirmas cada acción.** Antes de hacer nada, un diálogo dice cuánto se libera, qué se borra para siempre, qué va a la Papelera y qué más cambia (sesiones cerradas en las páginas, simuladores como nuevos, Papelera vaciada).

**Analizar no cambia nada.** Leer el disco nunca descarga archivos que solo están en iCloud, y los archivos con varios enlaces duros se cuentan una sola vez.

## Privacidad

- Limpia no tiene código de red ni dependencias que hagan peticiones de red. Sin analíticas, sin buscar actualizaciones, sin cuenta. Puedes comprobarlo en [`Cargo.toml`](Cargo.toml) y en el código.
- Escribe un solo archivo: el último análisis del disco de arranque (nombres de carpetas, tamaños y fechas) en `~/Library/Caches/dev.onilabs.limpia/disco.bin`, para que la próxima vez abra al instante. Se puede borrar sin problema, y Limpia nunca lo muestra como basura.
- Los únicos programas que ejecuta son `ps` (para ver qué carpetas usan los programas abiertos), `defaults read -g AppleAccentColor` (para usar tu color de acento), `xcrun simctl` (para listar y borrar simuladores), `docker system df` y `docker builder/image prune` (solo si Docker está instalado) y `open` (para mostrar el panel de Acceso total al disco en Ajustes del Sistema).

## Compilar desde el código

Necesitas macOS 12 o posterior, [Rust](https://rustup.rs) estable (1.95 o posterior, que es lo que pide eframe 0.38) y las Command Line Tools de Xcode (`xcode-select --install`).

```sh
git clone https://github.com/enderdev01/limpia.git
cd limpia
./build.sh                      # build/release/Limpia.app, con firma ad hoc
open build/release/Limpia.app
```

`./build.sh debug` crea `build/debug/Limpia.app`. En un Mac con Intel obtienes una versión para Intel. `cargo test` ejecuta las pruebas unitarias y de interfaz. Para probar la app con una carpeta personal de mentira en vez de la tuya, usa una compilación de depuración con `LIMPIA_HOME=/ruta/a/casa-falsa cargo run`; en ese modo Limpia no toca los simuladores, Docker ni la Papelera.

## Contribuir

Los reportes de errores y los pull requests son bienvenidos. Lee primero [CONTRIBUTING.md](CONTRIBUTING.md): abre un issue antes de un pull request, y mantén todo lo que borra archivos dentro de `src/clean.rs`, comprobado por `src/rules.rs`. Los problemas de seguridad se reportan en privado, como explica [SECURITY.md](SECURITY.md).

## Licencia

MIT, ver [LICENSE](LICENSE).

Los nombres de herramientas y apps (npm, Xcode, Docker, Chrome y otras) se usan solo para decir qué limpia Limpia. Limpia no está afiliada a ninguna de ellas.
