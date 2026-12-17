# Contratos e interfaces públicas

> Estado: **F2 y F3 completados (0.3.1)**. Las firmas describen la API pública real de los crates
> `neosdk-core`, `neosdk-http`, `neosdk-oidc`, `neosdk-neoid`, `neosdk-session`,
> `neosdk-neoserver` y la fachada `neosdk`. Mientras el proyecto esté en `0.x` la API puede
> cambiar con aviso en CHANGELOG.

## Convenciones generales

- Los nombres de API y código van en inglés; la documentación y los mensajes de producto en
  español.
- Los secretos usan `SecretString` (sin `Display`; `Debug` devuelve `SecretString(***)` y se
  zeroiza al caer); exponerlos requiere `expose_secret()` explícito.
- `SdkError` es `#[non_exhaustive]`; los errores concretos (`ConfigError`, `CryptoError`,
  `AuthenticationError`, `ProtocolError`, `TransportErrorKind`) son exhaustivos en `0.x`. Ningún
  error incluye tokens, códigos, cookies, secretos ni el cuerpo completo de una respuesta del
  proveedor.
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

Validación: sin credenciales embebidas, sin fragmentos, issuer sin query/fragmento (se conserva
la barra final de rutas no raíz), HTTPS obligatorio salvo HTTP loopback explícitamente habilitado;
redirect nativo custom scheme solo con flag explícito, sin comodines ni esquemas activos conocidos
(`javascript`, `data`, `file`, etc.); longitud de redirect ≤2048. `ProblemDetails` redacta
`detail`, `instance` y extensiones en `Debug`.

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
pub fn constant_time_eq(left: &[u8], right: &[u8]) -> bool; // digiere ambos con SHA-256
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
impl RetryPolicy {
    pub fn should_retry(&self, method: HttpMethod, attempt: u32, status: Option<u16>,
        transport_retryable: bool) -> bool;
    pub fn should_retry_with(&self, method: HttpMethod, attempt: u32, status: Option<u16>,
        transport_retryable: bool, explicitly_idempotent: bool) -> bool;
}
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
    pub fn idempotent(self, idempotent: bool) -> Self;
    pub fn raw_status(self, raw: bool) -> Self;
    pub async fn send(self) -> Result<HttpResponse, SdkError>;
}

pub struct HttpResponse { /* status, headers, bounded body */ }
impl HttpResponse {
    pub fn status(&self) -> u16;
    pub fn is_success(&self) -> bool;
    pub fn header(&self, name: &str) -> Option<&str>;
    pub fn body(&self) -> &[u8];
    pub fn into_body(self) -> Vec<u8>;
    pub fn error_for_status(self) -> Result<Self, SdkError>;
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, SdkError>;
}
```

Reglas: TLS estricto (sin opción insegura), CA adicional como PEM raíz validado al construir,
sin proxy de entorno (`.no_proxy()`), sin seguir redirecciones (304 se devuelve como respuesta),
límite de cuerpo comprobado por `Content-Length` y por streaming, timeout global sobre todos los
intentos y esperas, reintentos solo para `GET`/`HEAD` en 408/429/500/502/503/504 o errores de
transporte reintentables (fallo TLS no se reintenta), backoff con jitter acotado, `Retry-After`
delta-seconds o fecha HTTP hasta 60 s (si supera el límite no se reintenta; en 429 se devuelve
`RateLimited` con el valor acotado y en 503 el error HTTP), `problem+json` insensible a mayúsculas/parámetros con `status` normalizado
al HTTP real, cabeceras validadas, `User-Agent` con versión de SDK, `Authorization` nunca pasa por
logs.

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
pub struct UserInfo {
    pub subject: String, pub name: Option<String>, pub email: Option<String>,
    pub email_verified: Option<bool>, pub picture: Option<String>, pub locale: Option<String>,
    pub extra: BTreeMap<String, Value>,
}
pub struct IdTokenClaims {
    pub issuer: String, pub subject: String, pub audience: Vec<String>,
    pub expires_at: i64, pub issued_at: i64, pub not_before: Option<i64>,
    pub nonce: Option<String>, pub auth_time: Option<i64>, pub acr: Option<String>,
    pub amr: Vec<String>, pub azp: Option<String>, pub extra: BTreeMap<String, Value>,
}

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
fragmentos; `response_types_supported`/`grant_types_supported`/`S256`/`RS256` y método de
autenticación anunciados si hay lista; `alg=RS256`, `kid` obligatorio contra JWKS con TTL y
refresco único por ventana ante `kid` desconocido (sin refetch repetido ni carreras), rechazo de
claves no RSA/sig, RSA <2048 bits, `kid` duplicado, claves con `key_ops` incompatible y cabeceras
`jku`/`x5u`/`jwk`/`x5*`; `iss` exacto; `aud` contiene `client_id` y `azp` coherente con múltiples
audiencias; `sub` no vacío; `exp`/`iat`/`nbf` con skew ≤60 s; `nonce` obligatorio y exacto en
autorización (incluso si el host pasa `None`, se rechaza) y opcional en refresh pero exacto si
aparece (un ID token de refresh con `nonce` sin `expected_nonce` se rechaza); `redirect_uri` de
canje debe coincidir con el configurado; `exchange` y `refresh` usan `RetryPolicy::none()`;
`refresh` es single-flight por refresh token concurrente con contador de participantes (la
cancelación de un seguidor no rompe el vuelo compartido);
errores del proveedor se mapean a errores genéricos sin propagar `ProblemDetails`.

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
    pub request_offline_access: bool,
}
// Builders: new(...), with_application_permissions(...), with_organization(...),
// with_expected_organization(...), with_offline_access(...), with_post_logout_redirect(...),
// with_http(...), with_native_redirects().
// to_oidc_config() construye scopes (openid profile email + offline_access por defecto en
// confidenciales o con with_offline_access(true) + permisos con formato `<app>.*`) y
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

pub struct NeoIdLogin { pub identity: NeoIdIdentity, pub tokens: TokenSet }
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
UserInfo manda en organización, permisos y perfil vigentes; `org`/`org_id` deben formar pareja
coherente de una misma fuente y `sub` normalizado debe coincidir. El ID token validado es la
única fuente de `aal`/`amr`/`auth_time`/`sid` (con `aal` derivado de `acr` o `0` si no se declara);
UserInfo no puede elevar assurance y `email`/`email_verified` se resuelven como pareja cohesiva
de una misma fuente; si no hay ID token (`identity_from_userinfo` o refresh sin `id_token`) la
assurance es neutra y `sid` es `None`. Se rechazan `aal` negativos, `auth_time`
futuro y slugs con controles/espacios. Los permisos se limitan al conjunto devuelto por NeoID; el catálogo y la
autorización de negocio son del host.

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

## `neosdk-neoserver` (implementado en F3, feature `neoserver`)

Reexporta también `HttpClientConfig`, `HttpMethod` y `RetryPolicy` de `neosdk-http`.

```rust
pub const API_VERSION_HEADER: &str = "x-neoserver-api-version";
pub const DEFAULT_API_VERSION: &str = "v1";
pub const SUPPORTED_API_VERSIONS: &[&str] = &["v1"];
pub const DEFAULT_MAX_PAGE_SIZE: u32 = 100;
pub const MAX_MAX_PAGE_SIZE: u32 = 1000;
pub const DEFAULT_MAX_RESPONSE_BYTES: usize = 2 * 1024 * 1024;

pub trait BearerTokenSource: Send + Sync {
    fn token(&self) -> Option<SecretString>;
}
pub enum AuthSource { None, Bearer(Arc<dyn BearerTokenSource>) }

pub struct NeoServerConfig {
    pub base_url: String,
    pub api_version: String,
    pub http: HttpClientConfig,
    pub auth: AuthSource,
    pub max_page_size: u32,
}
impl NeoServerConfig {
    pub fn new(base_url: impl Into<String>) -> Self;
    pub fn with_http(self, http: HttpClientConfig) -> Self;
    pub fn with_api_version(self, api_version: impl Into<String>) -> Self;
    pub fn with_bearer(self, source: Arc<dyn BearerTokenSource>) -> Self;
    pub fn with_max_page_size(self, max_page_size: u32) -> Self;
    pub fn validate(&self) -> Result<(), ConfigError>;
}

pub struct Capability { pub name: String, pub version: u32 }
pub struct ServerLimits {
    pub default_page_size: Option<u32>,
    pub max_page_size: Option<u32>,
}
pub struct ServerCapabilities {
    pub api_version: String,
    pub supported_versions: Vec<String>,
    pub capabilities: Vec<Capability>,
    pub limits: ServerLimits,
}
impl ServerCapabilities {
    pub fn supports(&self, name: &str, minimum_version: u32) -> bool;
    pub fn supports_api_version(&self, expected: &str) -> bool;
    pub fn validate(&self, expected_version: &str) -> Result<(), SdkError>;
}

pub struct PageRequest { pub cursor: Option<String>, pub limit: Option<u32> }
// new, with_cursor, with_limit, validate(max_page_size)
pub struct CursorPage<T> { pub items: Vec<T>, pub next_cursor: Option<String> }
impl<T> CursorPage<T> { pub const fn has_next(&self) -> bool; }

pub struct NeoServerClient { /* config, HttpClient, caché de capabilities */ }
impl NeoServerClient {
    pub fn new(config: NeoServerConfig) -> Result<Self, SdkError>;
    pub fn config(&self) -> &NeoServerConfig;
    pub fn request(&self, method: HttpMethod, path: impl Into<String>) -> NeoServerRequest<'_>;
    pub fn get(&self, path: impl Into<String>) -> NeoServerRequest<'_>;
    pub async fn capabilities(&self) -> Result<ServerCapabilities, SdkError>;
    pub fn cached_capabilities(&self) -> Option<ServerCapabilities>;
    pub fn supports(&self, name: &str, minimum_version: u32) -> bool;
    pub async fn require_capability(&self, capability: &'static str, minimum_version: u32)
        -> Result<ServerCapabilities, SdkError>;
    pub async fn get_page<T: DeserializeOwned>(&self, path: &str, page: &PageRequest)
        -> Result<CursorPage<T>, SdkError>;
    pub fn client_credentials() -> Result<(), SdkError>; // siempre Unsupported
    pub const fn supported_api_versions() -> &'static [&'static str];
}

pub struct NeoServerRequest<'a> { /* builder */ }
impl NeoServerRequest<'_> {
    pub fn query(self, key: impl Into<String>, value: impl Into<String>) -> Self;
    pub fn query_opt(self, key: &str, value: Option<impl Into<String>>) -> Self;
    pub fn header(self, name: impl Into<String>, value: impl Into<String>) -> Self;
    pub fn correlation_id(self, id: impl Into<String>) -> Self;
    pub fn if_match(self, etag: impl Into<String>) -> Self;
    pub fn if_none_match(self, etag: impl Into<String>) -> Self;
    pub fn idempotency_key(self, key: impl Into<String>) -> Self;
    pub fn idempotent(self, idempotent: bool) -> Self;
    pub fn json<T: Serialize>(self, value: &T) -> Result<Self, SdkError>;
    pub fn max_response_bytes(self, max: usize) -> Self;
    pub fn timeout(self, timeout: Duration) -> Self;
    pub fn retry(self, policy: RetryPolicy) -> Self;
    pub async fn send(self) -> Result<NeoServerResponse, SdkError>;
}

pub struct NeoServerResponse { /* status, headers, body */ }
impl NeoServerResponse {
    pub const fn status(&self) -> u16;
    pub const fn is_success(&self) -> bool;
    pub fn header(&self, name: &str) -> Option<&str>;
    pub fn etag(&self) -> Option<&str>;
    pub fn request_id(&self) -> Option<&str>;
    pub fn body(&self) -> &[u8];
    pub fn json<T: DeserializeOwned>(&self) -> Result<T, SdkError>;
}
```

Contrato v1 congelado en [ADR-0009](../adr/0009-neoserver-client-contract-v1.md): cabecera de
versión (validada también en respuestas de error), `GET /capabilities`, sobre de página
`{items,next_cursor}` con cursor validado, `problem+json`, ETag/If-Match/If-None-Match (304
permitido), `Idempotency-Key` y bearer delegado validado. Rutas sin traversal (incluido percent
encoding) y cabeceras gestionadas/sensibles reservadas. 401 se mapea a
`AuthenticationError::TokenRejected(401)` usando el estado HTTP real; 403/409/412/422 permanecen
como `SdkError::Api(ProblemDetails)` para que el dominio decida. El cliente no implementa
sync/outbox/eventos y `client_credentials()` devuelve `Unsupported`.
