//! OpenAPI specification and Swagger UI endpoints.

use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse, Response};

/// Minimal OpenAPI 3.1 spec for Reebe — covers the core endpoints.
const OPENAPI_SPEC: &str = include_str!("../openapi.json");

/// Serve the OpenAPI JSON spec.
pub async fn openapi_spec() -> Response {
    (
        StatusCode::OK,
        [(header::CONTENT_TYPE, "application/json")],
        OPENAPI_SPEC,
    )
        .into_response()
}

/// Serve Swagger UI pointing at the OpenAPI spec.
///
/// The page may use the whole API, so it runs only the known files: `integrity` is the
/// SHA-384 of the file in the npm package of that version (update both together).
pub async fn swagger_ui() -> Html<String> {
    Html(
        r#"<!DOCTYPE html>
<html>
<head>
  <title>Reebe API — Swagger UI</title>
  <meta charset="utf-8"/>
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <link rel="stylesheet" type="text/css" href="https://unpkg.com/swagger-ui-dist@5.36.0/swagger-ui.css"
    integrity="sha384-z/AtSaOHGn5MJ5auAHXUypohywlIWLBZo1jeGmhdpVIbCnFhxAH92cwdV41oyINc" crossorigin="anonymous">
</head>
<body>
<div id="swagger-ui"></div>
<script src="https://unpkg.com/swagger-ui-dist@5.36.0/swagger-ui-bundle.js"
  integrity="sha384-fUpRgC19yPykTqzdrUbdAg8NTiu16NEKf9U12J+IJWCg8/1mEI8f2+PEIz60Wyd+" crossorigin="anonymous"></script>
<script>
window.onload = function() {
  SwaggerUIBundle({
    url: "/v2/api-docs",
    dom_id: '#swagger-ui',
    presets: [SwaggerUIBundle.presets.apis, SwaggerUIBundle.SwaggerUIStandalonePreset],
    layout: "StandaloneLayout",
    validatorUrl: null
  })
}
</script>
</body>
</html>"#
            .to_string(),
    )
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn swagger_ui_loads_only_files_with_a_known_hash() {
        let page = super::swagger_ui().await.0;
        let external = page.matches("https://").count();
        assert_eq!(external, 2);
        assert_eq!(page.matches("integrity=\"sha384-").count(), external);
        assert_eq!(page.matches("crossorigin=").count(), external);
        assert!(!page.contains("swagger-ui-dist@5/"));
    }
}
