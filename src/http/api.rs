use serde::Serialize;

/// Success envelope shared by the management API. Errors follow Laravel's
/// JSON convention (`{ "message": "..." }`), and validation errors also carry
/// an `errors` object.
#[derive(Serialize)]
pub struct Data<T> {
    pub data: T,
}

impl<T> Data<T> {
    pub fn new(value: T) -> Self {
        Self { data: value }
    }
}
