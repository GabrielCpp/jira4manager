use jira_api::{JiraError, ScreenField, Status};

#[derive(Debug, Clone)]
pub struct Change {
    pub chosen: Status,
    pub fields: Vec<ScreenField>,
}

impl Change {
    #[must_use]
    pub fn refused_names<'a>(&'a self, error: &'a JiraError) -> Option<Vec<&'a str>> {
        let JiraError::Status {
            code: 400,
            fields: refused,
            ..
        } = error
        else {
            return None;
        };
        let named = refused.iter().map(|error| {
            self.fields
                .iter()
                .find(|field| field.id == error.id)
                .map_or(error.id.as_str(), |field| field.name.as_str())
        });
        (!refused.is_empty()).then(|| named.collect())
    }
}

#[cfg(test)]
mod tests {
    use jira_api::{FieldError, JiraError, ScreenField};

    use super::Change;
    use crate::test_rows::status;

    fn refusal(code: u16, ids: &[&str]) -> JiraError {
        JiraError::Status {
            code,
            messages: Vec::new(),
            fields: ids
                .iter()
                .map(|id| FieldError {
                    id: (*id).to_owned(),
                    text: "required".to_owned(),
                })
                .collect(),
        }
    }

    #[test]
    fn a_400_naming_fields_takes_the_offers_name_else_the_id() {
        let change = Change {
            chosen: status("Done"),
            fields: vec![ScreenField {
                id: "resolution".to_owned(),
                name: "Resolution".to_owned(),
                required: true,
                has_default_value: false,
            }],
        };

        let refused = refusal(400, &["customfield_1", "resolution"]);

        assert_eq!(
            change.refused_names(&refused),
            Some(vec!["customfield_1", "Resolution"])
        );
        for other in [
            refusal(400, &[]),
            refusal(422, &["resolution"]),
            JiraError::Unreachable,
        ] {
            assert_eq!(change.refused_names(&other), None, "{other:?}");
        }
    }
}
