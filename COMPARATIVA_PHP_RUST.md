# PHP vs. Rust en esta app Laravel

Esta guía compara dos implementaciones del mismo backend. PHP y Rust exponen rutas equivalentes y comparten MySQL; lo que cambia es cómo cada lenguaje representa datos y organiza el código.

Laravel PHP es un framework maduro. Laravel Rust sigue en beta, así que sus APIs pueden cambiar entre versiones.

## Mapa rápido

| Tema | PHP | Rust |
|---|---|---|
| Variable | $name = 'Ana'; | let name = "Ana"; |
| Tipo | Dinámico; se pueden declarar tipos en parámetros y retornos | Estático; cada variable tiene un tipo conocido al compilar |
| Cambiar valor | Se reasigna directamente | let es inmutable; usa mut para reasignar |
| Lista dinámica | Array de PHP | Vec<T> |
| Mapa clave/valor | Array asociativo | HashMap<K, V> |
| Ausencia de dato | null y tipos anulables | Option<T> |
| Error esperado | Excepción | Result<T, E> |
| Función | function nombre(...): Tipo | fn nombre(...) -> Tipo |
| Datos con comportamiento | class | struct + impl |
| Comportamiento compartido | Interfaces y traits de PHP | Traits |
| Ciclo sobre valores | foreach | for valor in colección |
| Memoria | La administra el runtime de PHP | Ownership y borrowing comprobados por el compilador |
| Endpoint async | Normalmente función HTTP de Laravel | Handler async; espera operaciones con .await |

## 1. Variables y tipos

En PHP todas las variables empiezan con signo de dólar. El tipo se decide durante la ejecución y puede cambiar:

~~~php
$name = 'Ana';
$age = 20;
$isInstructor = false;

$name = 'Luis';     // reasigna la variable
$age = 'veinte';    // PHP permite cambiar el tipo
~~~

Rust no usa signo de dólar. El compilador infiere muchos tipos, pero una variable no se puede reasignar por defecto:

~~~rust
let name = "Ana";       // &str
let age: i32 = 20;      // tipo escrito explícitamente
let is_instructor = false;

// name = "Luis";       // no compila: name es inmutable

let mut displayed_name = String::from("Ana");
displayed_name = String::from("Luis");
~~~

Usa let mut solo cuando necesites cambiar el valor. Esta regla hace visibles las modificaciones posibles mientras lees el código.

## 2. Funciones y valores de retorno

En PHP se declara function, se indica el tipo de los parámetros y, si se desea, el tipo de retorno:

~~~php
function add(int $left, int $right): int
{
    return $left + $right;
}
~~~

En Rust se usa fn; los tipos son parte de la firma. La última expresión devuelve el valor si no termina en punto y coma:

~~~rust
fn add(left: i32, right: i32) -> i32 {
    left + right
}
~~~

Un punto y coma cambia una expresión en una instrucción que no devuelve ese valor. Es una diferencia frecuente al empezar con Rust.

## 3. Listas, arreglos y mapas

En PHP, array sirve tanto para listas como para mapas asociativos:

~~~php
$students = ['Ana', 'Luis'];
$roles = [
    'instructor' => 'Chema',
    'participant' => 'Ana',
];
~~~

Rust distingue las colecciones según su uso:

~~~rust
use std::collections::HashMap;

let students = vec!["Ana", "Luis"];       // lista que puede crecer
let fixed_numbers = [10, 20, 30];         // longitud fija: 3 elementos
let roles = HashMap::from([
    ("instructor", "Chema"),
    ("participant", "Ana"),
]);
~~~

Piensa en Vec<T> como la lista dinámica más común. Un arreglo [T; N] tiene longitud fija, y HashMap asocia claves con valores.

## 4. Ciclos

Un ciclo tradicional de PHP usa inicialización, condición e incremento:

~~~php
for ($i = 0; $i < count($students); $i++) {
    echo $students[$i] . PHP_EOL;
}

foreach ($students as $student) {
    echo $student . PHP_EOL;
}
~~~

Rust permite recorrer rangos y colecciones:

~~~rust
for i in 0..students.len() {
    println!("{}", students[i]);
}

for student in &students {
    println!("{student}");
}

for (index, student) in students.iter().enumerate() {
    println!("{index}: {student}");
}
~~~

El rango 0..3 incluye 0, 1 y 2; no incluye el límite final. El & antes de students recorre prestando la colección, sin moverla.

## 5. Condiciones y selección de casos

Los dos lenguajes tienen if/else. PHP también tiene match; Rust usa match como una expresión que debe cubrir todos los casos:

~~~php
$label = match ($status) {
    'open' => 'En curso',
    'closed' => 'Cerrada',
    default => 'Desconocida',
};
~~~

~~~rust
let label = match status {
    "open" => "En curso",
    "closed" => "Cerrada",
    _ => "Desconocida",
};
~~~

El guion bajo representa cualquier otro valor. En Rust, if también puede devolver un valor:

~~~rust
let label = if count == 0 { "Vacía" } else { "Con integrantes" };
~~~

## 6. Clases, structs y métodos

Una clase PHP puede combinar datos, constructor, métodos e herencia:

~~~php
class Student
{
    public function __construct(
        public int $id,
        public string $name,
    ) {
    }

    public function label(): string
    {
        return $this->name;
    }
}
~~~

Rust separa la estructura de datos de sus métodos. Los métodos se escriben en un bloque impl:

~~~rust
struct Student {
    id: i64,
    name: String,
}

impl Student {
    fn new(id: i64, name: String) -> Self {
        Self { id, name }
    }

    fn label(&self) -> &str {
        &self.name
    }

    fn rename(&mut self, name: String) {
        self.name = name;
    }
}
~~~

En PHP se accede al objeto con $this. En Rust, self representa el valor receptor: &self lo toma prestado para leerlo y &mut self lo toma prestado para modificarlo.

Rust no tiene herencia de clases. Para compartir comportamiento se suelen definir traits; las structs pueden implementar esos traits. PHP usa clases base e interfaces.

## 7. Ownership y referencias

PHP administra la memoria automáticamente. Rust también libera memoria automáticamente, pero su sistema de ownership comprueba durante la compilación quién es dueño de cada dato y cuándo se puede prestar.

~~~rust
fn greet(name: &str) {
    println!("Hola, {name}");
}

let name = String::from("Ana");
greet(&name);                 // presta name; name sigue disponible
println!("{name}");
~~~

El &str de greet es una referencia de solo lectura. El compilador rechaza referencias inválidas y modificaciones que podrían entrar en conflicto. En PHP normalmente no escribes estas reglas explícitamente.

## 8. Valores opcionales y errores

Una propiedad que puede faltar se representa en PHP con null o un tipo anulable:

~~~php
function findStudent(int $id): ?Student
{
    // devuelve un Student o null
}
~~~

En Rust la ausencia se representa con Option:

~~~rust
fn find_student(id: i64) -> Option<Student> {
    // Some(student) si existe; None si no existe
}
~~~

Las operaciones que pueden fallar suelen retornar Result:

~~~rust
fn load_student(id: i64) -> Result<Student, AppError> {
    let row = query_student(id)?; // si falla, retorna el error
    Ok(row)
}
~~~

En Rust, ? propaga un error hacia quien llamó a la función. En Laravel PHP los errores suelen expresarse como excepciones y Laravel los convierte en respuestas HTTP según su manejador de excepciones. No conviertas todos los errores en una respuesta exitosa: conserva el estado HTTP y el mensaje apropiado.

## 9. Un endpoint de esta aplicación

Comparemos GET /api/v1/classrooms. Requiere una sesión o un token Bearer y lista las aulas a las que pertenece el usuario actual.

En PHP, la ruta se declara dentro de los grupos /api, /v1 y auth:sanctum:

~~~php
Route::get('classrooms', [ClassroomController::class, 'index']);
~~~

El controlador recibe el usuario autenticado mediante Request y usa el Query Builder de Laravel:

~~~php
public function index(Request $request): JsonResponse
{
    $rooms = DB::table('classrooms')
        ->join(
            'classroom_memberships',
            'classrooms.id',
            '=',
            'classroom_memberships.classroom_id',
        )
        ->leftJoin('classroom_sessions as active_sessions', function (JoinClause $join): void {
            $join->on('active_sessions.classroom_id', '=', 'classrooms.id')
                ->where('active_sessions.status', '=', 'open')
                ->where('active_sessions.active_slot', '=', 1);
        })
        ->where('classroom_memberships.user_id', $request->user()->id)
        ->select(
            'classrooms.id',
            'classrooms.name',
            'classroom_memberships.role',
            'active_sessions.id as active_session_id',
            'active_sessions.opened_at as session_opened_at',
        )
        ->orderBy('classrooms.name')
        ->get();

    return response()->json(['data' => $rooms])
        ->header('Cache-Control', 'no-store');
}
~~~

En Rust, esta ruta se registra en el grupo protegido del router:

~~~rust
route.get("/classrooms", classrooms::index);
~~~

El handler recibe el usuario autenticado como parámetro, ejecuta SQL con un parámetro enlazado y convierte cada fila a JSON:

~~~rust
pub async fn index(
    Authenticated(user): Authenticated<User>,
) -> laravel::Result<Json<Value>> {
    let user_id = user.id;

    let rows = db::query!(
        "SELECT c.id, c.name, m.role, s.id AS active_session_id, \
         s.opened_at AS session_opened_at \
         FROM classrooms c \
         JOIN classroom_memberships m ON m.classroom_id = c.id \
         LEFT JOIN classroom_sessions s ON s.classroom_id = c.id \
             AND s.status = 'open' AND s.active_slot = 1 \
         WHERE m.user_id = {user_id} ORDER BY c.name"
    )
    .select()
    .await?;

    let mut classrooms = Vec::with_capacity(rows.len());

    for row in rows {
        let id: i64 = row.try_get("id")?;
        let name: String = row.try_get("name")?;
        let role: String = row.try_get("role")?;
        let active_session_id: Option<i64> = row.try_get("active_session_id")?;
        let session_opened_at: Option<laravel::time::Timestamp> =
            row.try_get("session_opened_at")?;

        classrooms.push(json!({
            "id": id,
            "name": name,
            "role": role,
            "active_session_id": active_session_id,
            "session_opened_at": session_opened_at,
        }));
    }

    Ok(Json(json!({ "data": classrooms })))
}
~~~

La idea y la forma del JSON coinciden: ambas respuestas usan la clave data. PHP aprovecha una colección que Laravel serializa; Rust construye un Vec y lo serializa con serde_json. El query builder de PHP y el macro SQL de Rust enlazan el ID del usuario como parámetro.

En la implementación actual, PHP también envía Cache-Control: no-store en este endpoint; Rust no establece explícitamente ese header aquí. Comparar el contrato también implica mirar encabezados, códigos de estado y errores, no solo el JSON.

## 10. Probar el mismo endpoint en ambos servidores

Con los dos backends iniciados y el mismo token de prueba:

~~~sh
curl -sS -H "Authorization: Bearer $TOKEN" \
  http://127.0.0.1:18080/api/v1/classrooms

curl -sS -H "Authorization: Bearer $TOKEN" \
  http://127.0.0.1:8000/api/v1/classrooms
~~~

PHP responde en el puerto 18080 y Rust en el 8000. El token Sanctum de la práctica puede usarse con ambos backends porque comparten la base y el esquema del token.

Compara:

1. El estado HTTP y la estructura del JSON.
2. Las aulas, roles y sesiones que aparecen para el mismo usuario.
3. Los encabezados de respuesta y el comportamiento cuando falta el token.
4. Los cambios en la base después de crear una sesión o dibujar un trazo.

Los valores de demostración del README son solo para local; no los uses en un servidor público.

## 11. Qué observar en una comparación justa

Los dos programas consultan la misma MySQL. Para comparar rendimiento, usa las mismas cuentas, datos, máquina, configuración y número de solicitudes. Registra latencia p50/p95, errores, CPU y memoria; no concluyas que un lenguaje es más rápido por una sola petición.

Rust usa handlers asíncronos y el código espera operaciones con .await. Eso cambia cómo se expresa la concurrencia, pero el rendimiento final también depende de la base, las consultas, la red, la configuración y la carga.

La parte de pizarra Rust aún no implementa la purga histórica de 7/30 días disponible en PHP. Para comparar comportamiento, toma en cuenta esa diferencia funcional además de la sintaxis.

## 12. Ejercicio sugerido

Elige una operación común, por ejemplo listar aulas o abrir una sesión. Localiza su ruta y handler en los dos repos, dibuja el recorrido solicitud → autenticación → validación → base de datos → JSON, y ejecuta la misma petición contra ambos puertos. Anota qué partes son del lenguaje, cuáles del framework y cuáles son decisiones propias de esta aplicación.
