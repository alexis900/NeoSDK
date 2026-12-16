# Contratos e interfaces públicas

> Estado: **F2 parcial (0.2.0)**. Las firmas describen la API pública real de los crates
> `neosdk-core`, `neosdk-http`, `neosdk-oidc`, `neosdk-neoid`, `neosdk-session` y `neosdk`.
> `neoserver` (F3) se marca como planificado. Mientras el proyecto esté en `0.x` la API puede
> cambiar con aviso en CHANGELOG.

## Convenciones generales

- Los nombres de API y código van en inglés; la documentación y los mensajes de producto en
  español.
- Los secretos usan `SecretString` (sin `Display`; `Debug` devuelve `SecretString(***)` y se
  zeroiza al caer); exponerlos requiere `expose_secret()` explícito.
- Los errores son enums `#[non_exhaustive]`; no incluyen tokens, códigos, cookies, secretos ni el
  cuerpo completo de una respuesta del proveedor.
- Las funciones de red devuelven `Result<T, SdkError>` y respetan timeouts/cancelación del
  runtime del host (`tokio` en Rust).
- No se usan singletons globales; toda dependencia externa se inyecta por configuración.

## `neosdk-core`

### Configuración y URLs

```rust
pub fn parse_issuer(value: &str, allow_loopback_http: bool) -> Result<String, ConfigError>;
pub fn parse_base_url(value: &str, allow_loopback_http: bool) -> Result<Url, ConfigError>;
pub fn parse_redirect_uri(
    value: &str,
    allow_loopback_http: bool,
    allow_custom_scheme: bool,
) -> Result<Url, ConfigError>;
pub fn validate_endpoint(field: &'static str, value: &str, allow_loopback_http: bool)
    -> Result<Url, ConfigError>;
```

Validación: sin credenciales embebidas, sin fragmentos, issuer sin query/fragmento, HTTPS
obligatorio salvo HTTP loopback explícitamente habilitado; redirect nativo custom scheme solo con
flag explícito; longitud de redirect ≤2048.

### Secretos y criptografía

```rust
pub struct SecretString(/* zeroized String */);
impl SecretString {
    pub fn new(value: impl Into<String>) -> Self;
    pub fn expose_secret(&self) -> &str;
    pub fn is_empty(&self) -> bool;
}

pub fn random_token() -> SecretString; // 256 bits base64url sin padding
pub fn sha256(value: &[u8]) -> [u8; 32];
pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool;
pub fn pkce_challenge(verifier: &str) -> String; // S256

pub struct TokenCipher { /* AES-256-GCM */ }
impl TokenCipher {
    pub fn new(master_key: &SecretString) -> Result<Self, CryptoError>; // ≥32 bytes, HKDF-SHA-256
    pub fn seal(&self, aad: &[u8], plaintext: &SecretString) -> Result<Vec<u8>, CryptoError>;
    pub fn open(&self, aad: &[u8], ciphertext: &[u8]) -> Result<SecretString, CryptoError>;
}
```

Formato de `seal`: versión `1` + nonce de 12 bytes + ciphertext/tag AES-256-GCM. El AAD se liga a
la fila/sesión.

### Tipos de identidad

```rust
pub struct OrganizationId(Uuid);
pub struct Subject(String);
pub struct Organization { pub id: OrganizationId, pub slug: String }
pub struct PermissionSet(BTreeSet<String>);
pub struct Assurance { pub aal: i16, pub amr: Vec<String>, pub auth_time: Option<i64> }
pub struct Profile {
    pub name: Option<String>, pub email: Option<String>,
    pub email_verified: Option<bool>, pub picture: Option<String>, pub locale: Option<String>,
}
pub struct Principal {
    pub subject: Subject,
    pub organization: Organization,
    pub permissions: PermissionSet,
    pub assurance: Assurance,
    pub provider_session_id: Option<String>,
    pub profile: Profile,
}
impl Principal {
    pub fn has_permission(&self, permission: &str) -> bool;
    pub fn require_permission(&self, permission: &'static str) -> Result<(), SdkError>;
    pub fn ensure_organization(&self, expected: &OrganizationId) -> Result<(), SdkError>;
    pub fn has_fresh_step_up(&self, max_age: Duration, now_unix: i64) -> bool;
}
```

### Errores

```rust
#[non_exhaustive]
pub enum SdkError {
    Configuration(ConfigError),
    Authentication(AuthenticationError), // NotAuthenticated, SessionExpired, InvalidState,
                                         // TokenRejected(u16), Revoked
    Authorization { required_permission: &'static str },
    OrganizationScope,
    Crypto(CryptoError),
    Transport(TransportError),           // kind: Timeout/Connect/Tls/Protocol/ResponseTooLarge/...
    RateLimited { retry_after: Option<Duration> },
    Api(Box<ProblemDetails>),            // problem+json o sintético about:blank
    Protocol(ProtocolError),             // InvalidToken, InvalidNonce, InvalidJwks,
                                         // InvalidResponse, MissingToken
    Unsupported { capability: &'static str },
    Storage,
}
```

`ProblemDetails` (RFC 9457) expone `kind` (`type`), `title`, `status`, `detail`, `instance` y
`extensions`, con `extension_str(name)` para miembros como `required_permission`.

## `neosdk-http`

```rust
pub struct HttpClientConfig {
    pub timeout: Duration,
    pub connect_timeout: Duration,
    pub max_response_bytes: usize,
    pub additional_root_ca_pem: Option<Vec<u8>>,
    pub user_agent_product: String,
    pub allow_loopback_http: bool,
    pub retry: RetryPolicy,
}

pub struct RetryPolicy { pub max_retries: u32, pub base_delay: Duration, pub max_delay: Duration }
pub struct HttpClient { /* reqwest::Client + política */ }

impl HttpClient {
    pub fn new(config: HttpClientConfig) -> Result<Self, SdkError>;
    pub fn request<'a>(&'a self, method: HttpMethod, url: Url) -> HttpRequest<'a>;
    pub fn request_url<'a>(&'a self, method: HttpMethod, url: &str)
        -> Result<HttpRequest<'a>, SdkError>;
}

pub struct HttpRequest<'a> { /* builder */ }
impl HttpRequest<'_> {
    pub fn header(self, name: &str, value: &str) -> Self;
    pub fn bearer(self, token: &SecretString) -> Self;
    pub fn basic_auth(self, username: &str, password: &SecretString) -> Self;
    pub fn correlation_id(self, id: &str) -> Self;
    pub fn form(self, fields: Vec<(String, String)>) -> Self;
    pub fn json<T: Serialize>(self, value: &T) -> Result<Self, SdkError>;
    pub fn max_response_bytes(self, max: usize) -> Self;
    pub fn timeout(self, timeout: Duration) -> Self;
    pub fn retry(self, policy: RetryPolicy) -> Self;
    pub async fn send(self) -> Result<HttpResponse, SdkError>;
}

pub struct HttpResponse { /* status, headers, bounded body */ }
impl HttpResponse {
    pub fn status(&self) -> u16;
    pub fn is_success(&self) -> bool;
    pub fn header(&self, name: &str) -> Option<&str>;
    pub fn body(&self) -> &[u8];
    pub fn into_body(self) -> Vec<u8>;
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, SdkError>;
}
```

Reglas: TLS estricto (sin opción insegura), CA adicional como PEM raíz, sin seguir redirecciones,
límite de cuerpo comprobado por `Content-Length` y por streaming, reintentos solo para `GET`/`HEAD`
en 408/429/500/502/503/504 o errores de transporte reintentables, backoff con jitter y
`Retry-After`, `User-Agent` con versión de SDK, `Authorization` nunca pasa por logs.

## `neosdk-oidc`

```rust
pub enum ClientAuth {
    Public,
    ConfidentialSecret(SecretString),          // client_secret_basic
    ConfidentialSecretPost(SecretString),      // legado documentado
}

pub struct OidcConfig {
    pub issuer: String,
    pub client_id: String,
    pub client_auth: ClientAuth,
    pub redirect_uri: String,
    pub post_logout_redirect_uri: Option<String>,
    pub scopes: Vec<String>,
    pub http: HttpClientConfig,
    pub extra_authorization_params: Vec<(String, String)>,
    pub allow_loopback_redirect: bool,
    pub allow_custom_scheme_redirect: bool,
}
// Constructor y builders: new(...), with_scopes(...), with_post_logout_redirect(...),
// with_http(...), with_extra_param(...), with_native_redirects().

pub struct AuthorizationRequest {
    pub url: Url,
    pub state: SecretString,
    pub nonce: SecretString,
    pub pkce_verifier: SecretString,
}
pub struct TokenSet {
    pub access_token: SecretString,
    pub refresh_token: Option<SecretString>,
    pub id_token: Option<SecretString>,
    pub token_type: String,
    pub expires_in: Duration,
    pub scope: Vec<String>,
}
pub struct UserInfo { /* sub, name, email, email_verified, picture, locale, extra */ }
pub struct IdTokenClaims { /* iss, sub, aud Vec, exp, iat, nonce, auth_time, acr, amr, azp, extra */ }

impl OidcClient {
    pub async fn discover(config: OidcConfig) -> Result<Self, SdkError>;
    pub fn config(&self) -> &OidcConfig;
    pub fn metadata(&self) -> &ProviderMetadata;
    pub fn begin_authorization(&self) -> Result<AuthorizationRequest, SdkError>;
    pub async fn exchange_code(&self, code: &str, redirect_uri: &str,
        pkce_verifier: &SecretString, expected_nonce: &SecretString) -> Result<TokenSet, SdkError>;
    pub async fn exchange_code_with_claims(&self, code: &str, redirect_uri: &str,
        pkce_verifier: &SecretString, expected_nonce: &SecretString)
        -> Result<(TokenSet, IdTokenClaims), SdkError>;
    pub async fn validate_id_token(&self, id_token: &str,
        expected_nonce: Option<&SecretString>) -> Result<IdTokenClaims, SdkError>;
    pub async fn refresh(&self, refresh_token: &SecretString) -> Result<TokenSet, SdkError>;
    pub async fn refresh_with_claims(&self, refresh_token: &SecretString,
        expected_nonce: Option<&SecretString>)
        -> Result<(TokenSet, Option<IdTokenClaims>), SdkError>;
    pub async fn userinfo(&self, access_token: &SecretString) -> Result<UserInfo, SdkError>;
    pub async fn revoke(&self, token: &SecretString, token_type_hint: Option<&str>)
        -> Result<(), SdkError>;
    pub fn end_session_url(&self, id_token_hint: &str) -> Result<Url, SdkError>;
}
```

Validación de discovery/ID token: `issuer` exacto; endpoints HTTPS (loopback explícito) sin
fragmentos; `S256`/`RS256` anunciados si hay lista; `alg=RS256`, `kid` obligatorio contra JWKS con
TTL, refresco único ante `kid` desconocido, rechazo de claves no RSA/sig, `jku`/`x5u`; `iss`
exacto; `aud` contiene `client_id`; `exp`/`iat` con skew ≤60 s; `nonce` obligatorio y exacto en
autorización; en refresh el nonce es opcional, pero si viene debe coincidir; `exchange` y
`refresh` usan `RetryPolicy::none()`.

## `neosdk-neoid`

```rust
pub struct NeoIdConfig {
    pub issuer: String,
    pub client_id: String,
    pub client_auth: ClientAuth,
    pub redirect_uri: String,
    pub post_logout_redirect_uri: Option<String>,
    pub application_permissions: Vec<String>,
    pub organization: Option<String>,
    pub expected_organization_id: Option<OrganizationId>,
    pub http: HttpClientConfig,
    pub allow_loopback_redirect: bool,
    pub allow_custom_scheme_redirect: bool,
}
// Builders: new(...), with_application_permissions(...), with_organization(...),
// with_expected_organization(...), with_post_logout_redirect(...), with_http(...),
// with_native_redirects().
// to_oidc_config() construye scopes (openid profile email offline_access + permisos) y
// neoid_organization.

pub type NeoIdIdentity = Principal;

pub fn identity_from_claims(
    claims: &IdTokenClaims,
    userinfo: Option<&UserInfo>,
    expected_organization: Option<&OrganizationId>,
) -> Result<NeoIdIdentity, SdkError>;
pub fn identity_from_userinfo(
    info: &UserInfo,
    expected_organization: Option<&OrganizationId>,
) -> Result<NeoIdIdentity, SdkError>;

pub struct NeoIdClient { /* OidcClient + perfil */ }
impl NeoIdClient {
    pub async fn discover(config: NeoIdConfig) -> Result<Self, SdkError>;
    pub fn config(&self) -> &NeoIdConfig;
    pub fn oidc(&self) -> &OidcClient;
    pub fn begin_authorization(&self) -> Result<AuthorizationRequest, SdkError>;
    pub async fn exchange_code(&self, code: &str, redirect_uri: &str,
        pkce_verifier: &SecretString, expected_nonce: &SecretString)
        -> Result<NeoIdLogin, SdkError>; // valida token + UserInfo + org esperada
    pub async fn validate_id_token(&self, id_token: &str,
        expected_nonce: Option<&SecretString>) -> Result<NeoIdIdentity, SdkError>;
    pub async fn refresh(&self, refresh_token: &SecretString,
        expected_nonce: Option<&SecretString>) -> Result<NeoIdLogin, SdkError>;
    pub async fn userinfo(&self, access_token: &SecretString) -> Result<NeoIdIdentity, SdkError>;
    pub async fn revoke_refresh(&self, refresh_token: &SecretString) -> Result<(), SdkError>;
    pub fn end_session_url(&self, id_token_hint: &str) -> Result<Url, SdkError>;
    pub fn client_credentials() -> Result<(), SdkError>; // siempre Unsupported
}
```

Normalización del perfil: `org_id` obligatorio y validado contra `expected_organization_id`;
UserInfo manda en organización, permisos y perfil vigentes; el ID token validado aporta
`aal`/`amr`/`auth_time`/`sid` (con `aal` derivado de `acr` o `0` si no se declara). Los permisos
se limitan al conjunto devuelto por NeoID; el catálogo y la autorización de negocio son del host.

## `neosdk-session` (implementado en F2, feature `session`)

```rust
pub const CSRF_HEADER: &str = "x-csrf-token";

pub struct NewSessionMaterial {
    pub session_token: SecretString,
    pub csrf_token: SecretString,
}
pub fn new_session_material() -> NewSessionMaterial;
pub fn hash_token(token: &str) -> [u8; 32];
pub fn verify_origin(expected_origin: &str, provided: Option<&str>) -> bool;
pub fn verify_csrf(expected_hash: &[u8], cookie_token: &str, header_token: &str) -> bool;
pub fn cookie_value<'a>(header: &'a str, name: &str) -> Option<&'a str>;

pub struct SessionCookieConfig { /* app + secure */ }
impl SessionCookieConfig {
    pub fn new(app: &str, secure: bool) -> Result<Self, ConfigError>;
    pub fn session_name(&self) -> &str;
    pub fn csrf_name(&self) -> &str;
    pub fn secure(&self) -> bool;
    pub fn session_cookie(&self, value: &str) -> Result<String, ConfigError>;
    pub fn csrf_cookie(&self, value: &str) -> Result<String, ConfigError>;
    pub fn clear_session_cookie(&self) -> String;
    pub fn clear_csrf_cookie(&self) -> String;
}
```

En producción genera `__Host-<app>_session` y `__Host-<app>_csrf`; en desarrollo sin `Secure` usa
`<app>_session`/`<app>_csrf`. No impone esquema SQL ni store: NeoHub conserva `hub_sessions` y
`login_requests` y usa `TokenCipher` de `neosdk-core`.

## Planificado (no implementado en F1/F2)

### `neosdk-neoserver` (F3)

Cliente opcional con `NeoServerConfig`, `NeoServerClient`, capabilities/versionado,
`problem+json`, paginación por cursor, ETag/If-Match y `BearerTokenSource`. No existirá
`sync`/`outbox`/`events` en la API sin ADR y dos consumidores reales.
