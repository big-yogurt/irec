/// Роль API-ключа.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Role {
    /// Оператор: просмотр состояния, журнала и статусов.
    Operator,
    /// Инженер: журнал, статистика, пороги и запросы на дообучение.
    Engineer,
    /// Администратор: полный доступ, включая публикацию модели.
    Admin,
}

impl Role {
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "operator" => Some(Role::Operator),
            "engineer" => Some(Role::Engineer),
            "admin" => Some(Role::Admin),
            _ => None,
        }
    }

    pub fn allows(&self, op: Operation) -> bool {
        match self {
            Role::Operator => matches!(op, Operation::ViewStatus | Operation::ViewJournal),
            // Инженер может изменять пороги и отправлять запросы на дообучение.
            Role::Engineer => !matches!(
                op,
                Operation::PublishModel
                    | Operation::ManageKeys
                    | Operation::ConfigureCameras
                    | Operation::CreateBackup
                    | Operation::ManageTraining
            ),
            Role::Admin => op != Operation::RequestRetrain,
        }
    }
}

/// Операции, на которые проверяется право.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Operation {
    /// Просмотр состояния камер.
    ViewStatus,
    /// Просмотр журнала событий.
    ViewJournal,
    /// Просмотр статистики и отчётов.
    ViewStats,
    /// Управление камерами.
    ConfigureCameras,
    /// Управление порогами.
    SetThresholds,
    /// Управление API-ключами.
    ManageKeys,
    /// Публикация модели.
    PublishModel,
    /// Запрос на дообучение.
    RequestRetrain,
    /// Экспорт отчёта.
    ExportReport,
    CreateBackup,
    /// Запуск, остановка и выпуск модели из задания обучения.
    ManageTraining,
    /// Просмотр своих заданий и разрешённых результатов.
    ViewTraining,
}

#[derive(Clone, Debug)]
pub struct Access {
    pub key_id: i64,
    pub role: Role,
    pub prefix: String,
    /// None means access to all cameras. An empty list grants no camera access.
    pub cameras: Option<Vec<String>>,
}

impl Access {
    pub fn allows_camera(&self, external_id: &str) -> bool {
        self.cameras
            .as_ref()
            .is_none_or(|cameras| cameras.iter().any(|id| id == external_id))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn role_permissions() {
        // Оператор: только просмотр.
        assert!(Role::Operator.allows(Operation::ViewStatus));
        assert!(Role::Operator.allows(Operation::ViewJournal));
        assert!(!Role::Operator.allows(Operation::ViewStats));
        assert!(!Role::Operator.allows(Operation::ConfigureCameras));
        assert!(!Role::Operator.allows(Operation::SetThresholds));
        assert!(!Role::Operator.allows(Operation::ManageKeys));
        assert!(!Role::Operator.allows(Operation::PublishModel));
        assert!(!Role::Operator.allows(Operation::RequestRetrain));
        assert!(!Role::Operator.allows(Operation::ManageTraining));
        assert!(!Role::Operator.allows(Operation::ViewTraining));
        assert!(!Role::Engineer.allows(Operation::ManageTraining));
        assert!(Role::Engineer.allows(Operation::ViewTraining));
        assert!(Role::Admin.allows(Operation::ManageTraining));
        assert!(Role::Admin.allows(Operation::ViewTraining));

        // Инженер управляет порогами и создаёт запросы на дообучение.
        assert!(!Role::Engineer.allows(Operation::ConfigureCameras));
        assert!(Role::Engineer.allows(Operation::SetThresholds));
        assert!(!Role::Engineer.allows(Operation::ManageKeys));
        assert!(Role::Engineer.allows(Operation::RequestRetrain));
        assert!(!Role::Engineer.allows(Operation::PublishModel));

        // Администратор публикует модели и не инициирует запросы на дообучение.
        assert!(Role::Admin.allows(Operation::PublishModel));
        assert!(!Role::Admin.allows(Operation::RequestRetrain));
    }
}
