# Ejemplos de integración

Los ejemplos compilables están en `examples/` y participan en la CI. Los fragmentos siguientes
reflejan la API real de `0.3.1`.

## 1. Backend con cliente confidencial y sesión propia (NeoHub / NeoDNS / NeoStore)

```rust
use neosdk::neoid::{ClientAuth, NeoIdClient, NeoIdConfig};
use neosdk::{SecretString, TokenCipher};

// 1. Construcción una vez al arrancar; falla rápido si la configuración es inválida.
let client = NeoIdClient::discover(
    NeoIdConfig::new(
        "https://id.home.arpa",
        "neohub",
        ClientAuth::ConfidentialSecret(SecretString::new(secret)),
        "https://hub.home.arpa/v1/auth/callback",
    )
    .with_organization("homelab")
    .with_expected_organization(org_id)
    .with_post_logout_redirect("https://hub.home.arpa/")
    .with_application_permissions(["neohub.app.read", "neohub.app.manage"]),
).await?;

// 2. Login: la aplicación guarda los secretos de la petición en su almacén cifrado.
let request = client.begin_authorization()?;
save_login_state(state_hash(&request.state), &request, &cipher).await?;
redirect(request.url);

// 3. Callback: consume el estado de un solo uso y valida token + UserInfo + organización.
let pending = consume_login_state(state_hash(&state)).await?;
let login = client.exchange_code(
    &code,
    "https://hub.home.arpa/v1/auth/callback",
    &pending.pkce_verifier,
    &pending.nonce,
).await?;
login.identity.require_permission("neohub.app.read")?;
login.identity.ensure_organization(&org_id)?;
// La app crea su propia sesión/cookie/CSRF y cifra login.tokens con TokenCipher.

// 4. Renovación: rota el refresh y revalida UserInfo.
let refreshed = client.refresh(
    login.tokens.refresh_token.as_ref().expect("offline_access"),
    None,
).await?;
```

Responsabilidad del host: tabla/migración de sesiones, política idle/absoluta, CSRF de mutaciones,
revalidación UserInfo, auditoría y códigos HTTP. `TokenCipher` (AES-256-GCM + HKDF + AAD) está en
`neosdk-core` para cifrar los tokens en el almacén propio.

## 2. App nativa con NeoID opcional (patrón NeoLists)

```rust
use neosdk::neoid::{ClientAuth, HttpClientConfig, NeoIdClient, NeoIdConfig};

// La app Android (Custom Tabs) genera PKCE/state/nonce y abre el navegador del sistema.
// Envía code + code_verifier al backend; nunca hay client_secret en la app.

// En el backend Rust (cliente público, sin secreto):
let client = NeoIdClient::discover(
    NeoIdConfig::new(
        "https://id.home.arpa",
        "neolist-native",
        ClientAuth::Public,
        "http://127.0.0.1:8765/callback",
    )
    .with_native_redirects()
    .with_http(HttpClientConfig {
        allow_loopback_http: true, // solo para el issuer loopback de pruebas
        ..HttpClientConfig::default()
    }),
).await?;

let login = client.exchange_code(&code, &redirect_uri, &verifier, &expected_nonce).await?;
link_local_user(login.identity, &login.tokens).await?;
// La sesión local (JWT/refresh de la app) no la gestiona NeoID ni NeoSDK.

// Si el backend recibe solo un id_token ya emitido:
let identity = client.validate_id_token(&id_token, Some(&expected_nonce)).await?;
```

Si NeoID no está configurado, esta ruta no existe y la app funciona con su identidad local.
El backend debe fijar `with_expected_organization` o validar la organización antes de enlazar.

## 3. Comprobar capacidades no soportadas

```rust
use neosdk::{SdkError};
use neosdk::neoid::NeoIdClient;

match NeoIdClient::client_credentials() {
    Err(SdkError::Unsupported { capability }) => {
        // NeoID 0.x no ofrece client_credentials; usar token delegado de usuario.
        eprintln!("unsupported: {capability}");
    }
    _ => unreachable!(),
}
```

## 4. Cliente HTTP genérico

```rust
use neosdk::http::{HttpClient, HttpClientConfig, HttpMethod};
use url::Url;

let http = HttpClient::new(HttpClientConfig::default())?;
let response = http
    .request(HttpMethod::Get, Url::parse("https://server.home.arpa/v1/meta")?)
    .correlation_id("req-123")
    .send()
    .await?;
let value: serde_json::Value = response.json()?;
```

Reintentos acotados para `GET`/`HEAD` y mutaciones explícitamente idempotentes, límite de cuerpo,
TLS estricto y errores `problem+json` tipados.

## 5. Sesión de aplicación con `neosdk-session`

```rust
use neosdk::session::{SessionCookieConfig, hash_token, new_session_material, verify_csrf};

let cookies = SessionCookieConfig::new("neohub", true)?;
let material = new_session_material();
let token_hash = hash_token(material.session_token.expose_secret());
// El host guarda token_hash y el hash CSRF en su tabla y cifra los tokens OIDC con TokenCipher.
let set_cookie = cookies.session_cookie(material.session_token.expose_secret())?;
let csrf_cookie = cookies.csrf_cookie(material.csrf_token.expose_secret())?;
// En mutaciones: doble envío cookie/header y comparación con el hash almacenado.
let ok = verify_csrf(&stored_csrf_hash, cookie_token, header_token);
```

NeoHub es el ejemplo real de uso: `crates/neohub-identity` conserva sus tablas y revalidación,
pero delega cookies, CSRF y `TokenCipher` en NeoSDK.

## 6. Cliente opcional de NeoServer

```rust
use std::sync::Arc;
use neosdk::http::HttpClientConfig;
use neosdk::neoserver::{
    BearerTokenSource, CursorPage, NeoServerClient, NeoServerConfig, PageRequest,
};

struct HostToken(Option<neosdk::SecretString>);
impl BearerTokenSource for HostToken {
    fn token(&self) -> Option<neosdk::SecretString> { self.0.clone() }
}

let client = NeoServerClient::new(
    NeoServerConfig::new("https://server.home.arpa/api")
        .with_http(HttpClientConfig {
            allow_loopback_http: false,
            max_response_bytes: neosdk::neoserver::DEFAULT_MAX_RESPONSE_BYTES,
        user_agent_product: "neohub/0.3.1".to_owned(),
            ..HttpClientConfig::default()
        })
        .with_bearer(Arc::new(HostToken(Some(delegated_access_token)))),
)?;
let capabilities = client.capabilities().await?;
if capabilities.supports_api_version("v1") {
    let page: CursorPage<serde_json::Value> = client
        .get_page("/items", &PageRequest::new().with_limit(25))
        .await?;
    // La aplicación decide qué hace con items/next_cursor; el SDK no implementa sync.
}
// NeoID 0.x aún no ofrece auth máquina-a-máquina:
assert!(matches!(
    NeoServerClient::client_credentials(),
    Err(neosdk::SdkError::Unsupported { capability: "client_credentials" })
));
```

El ejemplo compilable es `examples/neoserver-client`. La feature `neoserver` es opt-in y no
afecta a `neoid`/`session`/`http`.

## 7. Fixtures de conformidad

```bash
cargo run -q -p neosdk-conformance -- fixtures
```

Ejecuta los vectores neutrales de `fixtures/oidc`, `fixtures/neoid` y `fixtures/http` (incluido
`fixtures/http/neoserver.json`) contra la implementación Rust. Los futuros adaptadores
TypeScript/Kotlin deben ejecutar los mismos ficheros.
