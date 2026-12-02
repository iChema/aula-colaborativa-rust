use laravel::db;
use laravel::db::seeder;
use laravel::model::create;

use crate::models::User;

#[seeder(default, without_events)]
pub async fn database() -> laravel::Result<()> {
    let instructor = match User::first_where(User::email.eq("profesor@aula.local")).await? {
        Some(user) => user,
        None => {
            create!(User::factory() {
                name: "Profesora de prueba",
                email: "profesor@aula.local",
            })
            .await?
        }
    };
    let student = match User::first_where(User::email.eq("alumno@aula.local")).await? {
        Some(user) => user,
        None => {
            create!(User::factory() {
                name: "Alumno de prueba",
                email: "alumno@aula.local",
            })
            .await?
        }
    };

    let classroom_name = "Aula de comparación";
    let existing_classroom = db::query!("SELECT id FROM classrooms WHERE name = {classroom_name} LIMIT 1")
        .select_one()
        .await?;
    let classroom_id = if let Some(classroom) = existing_classroom {
        classroom.try_get::<i64>("id")?
    } else {
        let now = laravel::now().timestamp();
        db::query!("INSERT INTO classrooms (name, created_at, updated_at) VALUES ({classroom_name}, {now}, {now})")
            .insert_returning_id()
            .await?
            .unwrap_or_default()
    };

    let instructor_id = instructor.id;
    let student_id = student.id;
    let now = laravel::now().timestamp();
    for (user_id, role) in [(instructor_id, "instructor"), (student_id, "participant")] {
        db::query!(
            "INSERT IGNORE INTO classroom_memberships (classroom_id, user_id, role, created_at, updated_at) \
             VALUES ({classroom_id}, {user_id}, {role}, {now}, {now})"
        )
        .insert()
        .await?;
    }

    Ok(())
}
