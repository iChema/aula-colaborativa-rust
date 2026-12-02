# Aula colaborativa · backend Laravel Rust

Implementación Rust del backend de la pizarra colaborativa. Conserva las rutas de la API y los eventos Reverb para que el mismo cliente web o móvil pueda apuntar a PHP o a Rust.

Laravel Rust está en beta y puede cambiar antes de llegar a 1.0. Este proyecto usa la versión fijada en Cargo.lock.

## Cómo comparte la base con PHP

Los dos proyectos se conectan a la misma base MySQL local: base aula, usuario aula y puerto 13306. Las migraciones tienen una sola fuente: el repo PHP. Ejecuta sus migraciones antes de iniciar este backend. Rust no crea ni altera tablas por su cuenta.

Ambos backends comparten usuarios, aulas, sesiones, participantes, membresías, leases y trazos. Los tokens Bearer siguen el formato Sanctum, así que se pueden usar contra ambas APIs. Las sesiones web por cookie son propias de cada backend.

La tabla jobs también es compartida, pero PHP procesa trabajos de la cola php y Rust los de rust. Mantén DB_QUEUE=php en PHP y DB_QUEUE=rust en este proyecto para que cada worker atienda solo sus trabajos.

## Qué instalar

En macOS instala:

- Rust estable 1.99 o posterior, junto con Cargo, usando rustup.
- Node.js 24 LTS y npm para compilar la página incluida y sus recursos.
- Git.
- [Docker Desktop](https://www.docker.com/products/docker-desktop/) o [OrbStack](https://orbstack.dev/) para iniciar la base MySQL del repo PHP.
- Las herramientas de línea de comandos de Xcode si macOS aún no las tiene. No necesitas instalar Xcode completo.

No necesitas Composer ni PHP instalados en macOS para ejecutar este proyecto. El Laravel CLI tampoco es necesario porque el proyecto Rust ya está creado; usa los comandos Cargo de abajo.

Instala Rust con rustup:

~~~sh
xcode-select --install
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
rustup update stable
rustc --version
cargo --version
~~~

Si las herramientas de Apple ya están instaladas, omite xcode-select. Instala Node.js LTS desde el [sitio oficial de Node.js](https://nodejs.org/) y confirma npm con npm --version. La versión de Laravel Rust que usa este repo requiere Rust 1.99 o posterior; el manifiesto fija el mínimo.

## Preparar la base compartida

Coloca ambos repositorios en carpetas hermanas. Sigue la sección «Primera instalación» del [README PHP](../aula-colaborativa-php/README.md) para crear .env, instalar Composer en el contenedor, iniciar MySQL y aplicar las migraciones. MySQL se publica en 127.0.0.1:13306 para que este proyecto pueda conectarse.

Desde este repositorio prepara Rust. Copia el entorno solo la primera vez; si ya existe .env, consérvalo:

~~~sh
cp .env.example .env
cargo run -- key:generate
npm ci
npm run build
~~~

El DATABASE_URL de .env ya apunta a los valores locales de .env.example del repo PHP. Si cambiaste DB_DATABASE, DB_USERNAME o DB_PASSWORD en el PHP, cambia DATABASE_URL aquí también. Si MySQL está detenido, vuelve a iniciarlo desde el repo PHP con docker compose up -d mysql.

No ejecutes cargo run -- migrate en este proyecto: las migraciones compartidas se ejecutan desde PHP.

## Datos de demostración

Con la base MySQL creada y migrada, ejecuta una sola vez:

~~~sh
cargo run -- db:seed
~~~

Esto agrega una profesora, un alumno y el aula de comparación a la base compartida. Las cuentas locales son profesor@aula.local y alumno@aula.local; ambas usan la contraseña password. Solo son datos para prácticas locales. También aparecerán al consultar la API PHP porque ambos servidores leen las mismas tablas.

## Levantar el backend Rust

En una terminal, desde la raíz de este proyecto:

~~~sh
cargo run
~~~

La API escucha en http://localhost:8000 y /up confirma que está disponible. Para eventos en tiempo real y procesamiento de trabajos, deja estas dos órdenes en terminales separadas:

~~~sh
cargo run -- reverb:start
cargo run -- queue:work
~~~

Reverb escucha en el puerto 18083. La cola Rust procesa únicamente los trabajos marcados como rust. Para detener un proceso, presiona Ctrl+C en su terminal.

Para revisar rutas y comandos disponibles:

~~~sh
cargo run -- route:list
cargo run -- list
~~~

## Comparar PHP y Rust con el mismo cliente

PHP responde en http://localhost:18080 y su Reverb en ws://localhost:18081. Rust responde en http://localhost:8000 y su Reverb en ws://localhost:18083.

Para usar los clientes existentes, apunta el cliente web a Rust:

~~~dotenv
NEXT_PUBLIC_API_URL=http://localhost:8000
NEXT_PUBLIC_REVERB_WS_URL=ws://localhost:18083
NEXT_PUBLIC_REVERB_APP_KEY=aula-rust-public-key
~~~

Para volver a PHP, cambia la URL de API a http://localhost:18080 y Reverb a ws://localhost:18081. Usa la clave REVERB_APP_KEY que generó Laravel PHP en el .env de aquel repo. En Expo se usan los mismos valores con el prefijo EXPO_PUBLIC_ en lugar de NEXT_PUBLIC_. En un teléfono físico, reemplaza localhost por la IP local de la computadora y ajusta los listeners para aceptar conexiones de la red.

## Comparar PHP y Rust

Consulta la [guía comparativa](COMPARATIVA_PHP_RUST.md) para ver equivalencias de sintaxis y el mismo endpoint implementado en los dos backends.

## Qué incluye

- Inicio de sesión web con cookie y protección CSRF, además de tokens Bearer de 24 horas compatibles con Sanctum.
- Aulas, sesiones, participantes y permisos por membresía.
- Turno exclusivo del lápiz de 30 segundos, cola FIFO y recuperación del instructor.
- Trazos versionados e idempotentes, limpieza versionada y eventos privados Reverb.
- Recuperación paginada y snapshots current/previous.

Los snapshots se compactan mediante la cola Rust y también bajo demanda al consultar cambios. La purga histórica de 7/30 días disponible en PHP no está implementada en esta versión Rust.

## Detener y cuidar los datos

Para detener MySQL, usa docker compose down desde el repo PHP; el volumen conserva la base. No uses docker compose down --volumes salvo que quieras borrar deliberadamente todos los datos de la práctica.

## Fuentes oficiales

- [Instalación de Laravel Rust](https://laravel.com/rust/docs/installation)
- [Instalación oficial de Rust con rustup](https://rust-lang.org/tools/install/)
- [Node.js](https://nodejs.org/)
