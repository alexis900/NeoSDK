# Arquitectura

## Principios rectores

1. **Librería, no servicio.** NeoSDK se compila dentro de cada aplicación; no añade un proceso,
   una base de datos ni un salto de red obligatorio.
2. **Frontera por contrato.** Los protocolos (OIDC/OAuth 2.0, HTTP/JSON, `problem+json`) son la
   interfaz; el SDK no expone tipos internos de NeoID ni de NeoServer.
3. **Autoridad fuera.** NeoID decide identidad y permisos; cada aplicación decide autorización de
   sus recursos y persistencia de sus sesiones/datos.
4. **Opcionalidad real.** Los módulos se activan por feature; ninguna aplicación debe importar
   NeoServer para usar NeoID, ni NeoID para usar el cliente HTTP, ni el SDK para funcionar offline.
5. **Reutilización demostrada.** Solo se extrae lo que usan al menos dos consumidores reales o lo
   que está aislado con un segundo consumidor claro (ver ADR-0003).
6. **Seguridad por defecto.** TLS verificado, sin `unsafe`, secretos redactados, límites de
   tamaño/tiempo, errores sin datos sensibles y dependencias auditadas.

## Vista lógica

```mermaid
flowchart TB
  subgraph Consumidores
    APP1[NeoHub / NeoDNS / NeoStore backend]
    APP2[NeoLists backend + app Android]
    APP3[Futura app Rust / TS / Kotlin]
  end

  subgraph Facade["neosdk (fachada estable)"]
    NEOID[neosdk-neoid<br/>perfil NeoID y claims]
    OIDC[neosdk-oidc<br/>RP OIDC/OAuth 2.0 genérico]
    SESSION[neosdk-session<br/>primitivas de sesión/CSRF/cifrado]
    SERVER[neosdk-neoserver<br/>cliente opcional]
  end

  subgraph Base["Base interna"]
    HTTP[neosdk-http<br/>cliente HTTP seguro]
    CORE[neosdk-core<br/>errores, config, redacción, versión]
  end

  subgraph Externos["Contratos externos"]
    IDP[NeoID<br/>OIDC / OAuth 2.0 / JWKS / UserInfo]
    NS[NeoServer<br/>API REST versionada]
  end

  APP1 --> NEOID
  APP1 --> SESSION
  APP1 -.-> SERVER
  APP2 --> NEOID
  APP3 --> OIDC
  APP3 -.-> SERVER

  NEOID --> OIDC
  NEOID --> CORE
  OIDC --> HTTP
  OIDC --> CORE
  SESSION --> CORE
  SERVER --> HTTP
  SERVER --> CORE
  HTTP --> CORE

  OIDC -->|HTTPS discovery, authorize, token, JWKS, UserInfo, revoke, logout| IDP
  SERVER -->|HTTPS API JSON / problem+json| NS
```

### Componentes

| Componente | Tipo | Responsabilidad | Depende de |
|---|---|---|---|
| `neosdk-core` | Biblioteca interna | Errores tipados, configuración/validación de endpoints, redacción, versión, tipos de principal/permiso, utilidades criptográficas de bajo nivel (hash, random, cifrado de secretos) | Dependencias criptográficas mantenidas |
| `neosdk-http` | Biblioteca interna | Builder HTTP con TLS estricto y CA adicional explícita, timeouts, límites de respuesta, reintentos acotados, correlación, `User-Agent` con versión, parseo `problem+json` | `core`, `reqwest`/`rustls` |
| `neosdk-oidc` | Biblioteca pública | Flujo Authorization Code + PKCE (cliente confidencial o público), discovery, JWKS con caché y refresco por `kid`, validación RS256, canje, refresh rotatorio, UserInfo, revocación y URL de logout; soporta canje delegado en backend (app nativa) | `core`, `http`, `jsonwebtoken`/JOSE mantenido |
| `neosdk-neoid` | Biblioteca pública | Perfil NeoID: configuración (`issuer`, `client_id`, `organization`), scopes `neoid.*`/permisos de aplicación, extracción normalizada de claims (`sub`, `org`, `org_id`, `permissions`, `aal`, `amr`, `auth_time`, `sid`), reglas de ámbito y logout | `core`, `oidc` |
| `neosdk-session` | Biblioteca pública opcional | Generación de tokens opacos, hash SHA-256, cookies `__Host-`/CSRF de doble envío, `TokenCipher` de `core` AES-256-GCM/HKDF con AAD; la expiración/rotación es política del host; sin SQL ni store obligatorio | `core` |
| `neosdk-neoserver` | Biblioteca pública opcional | Cliente HTTP de NeoServer: API versionada, capability negotiation, paginación, ETag/If-Match, errores, reintentos idempotentes y bearer token opcional | `core`, `http` |
| `neosdk` | Fachada pública | Reexporta la API estable y controla features; oculta módulos internos y solo expone las excepciones contractuales `url::Url`/`serde_json::Value` | Todos los públicos |
| `tools/conformance` | Herramienta de desarrollo | Ejecuta fixtures/vectores OIDC y HTTP neutrales al lenguaje contra la implementación Rust y futuros adaptadores | `neosdk-*`, `anyhow`, `axum`, `jsonwebtoken`, `serde_json`, `tokio` |

`tools/conformance` no es un componente de runtime ni se publica como SDK.

## Modelo de ejecución y despliegue

```mermaid
sequenceDiagram
  participant B as Navegador/App
  participant A as Aplicación (host)
  participant S as NeoSDK (en proceso)
  participant I as NeoID
  participant N as NeoServer (opcional)

  B->>A: Solicita login
  A->>S: begin_authorization()
  S-->>A: URL + state/nonce/verifier
  A-->>B: Redirige a NeoID (state guardado por la app)
  B->>I: /oauth2/authorize (PKCE)
  I-->>B: Redirect callback con code
  B->>A: /callback?code&state
  A->>S: exchange_code(code, verifier, nonce)
  S->>I: POST /oauth2/token
  I-->>S: tokens + id_token
  S-->>A: Identity/Principal + tokens (redactados en logs)
  A->>A: crea su sesión/cookie/política propia
  A->>S: cliente NeoServer con bearer opcional
  S->>N: petición versionada (si la app lo decide)
```

- El SDK no guarda estado entre llamadas más allá de cachés internas seguras (JWKS) y clientes
  HTTP; los secretos de autorización (`state`, `nonce`, `verifier`) los persiste el host en el
  lugar que elija (memoria, sesión de servidor cifrada, DataStore/Keystore en móvil).
- La caché JWKS se comparte dentro del proceso y se refresca ante `kid` desconocido; nunca confía
  en `jku`/`x5u` ni en el algoritmo declarado por el token.
- Los errores no incluyen tokens, códigos de autorización, cookies ni cuerpos completos de
  respuestas del proveedor.

## Flujos de identidad

### Aplicación con backend y sesión propia (NeoHub, NeoDNS, NeoStore)

1. El backend crea la petición de autorización con PKCE, `state`, `nonce` y
   `neoid_organization` si aplica; guarda los secretos en su almacén cifrado.
2. En callback consume el estado de un solo uso, canjea el código con
   `client_secret_basic` (o `client_secret_post` mientras NeoID lo admita) y valida el ID token.
3. Consulta UserInfo para permisos/membresía vigentes, valida `sub`/`org`/`org_id` y crea su
   sesión opaca con su propia cookie/CSRF y almacén.
4. En peticiones posteriores revalida UserInfo según su política y rota el refresh antes de
   caducar el access token; si falla o se reutiliza, revoca su sesión local.
5. En logout revoca el refresh en NeoID, cierra su sesión y redirige al `end_session_endpoint`
   con `id_token_hint` y `post_logout_redirect_uri` registrados.

### Aplicación nativa con backend (NeoLists, futuro Android)

1. La app móvil genera PKCE/`state`/`nonce` y abre el navegador del sistema (Custom Tabs), nunca
   un WebView embebido, con redirect loopback o esquema privado registrado.
2. El backend valida el `state`, canjea el código como cliente público (sin secreto) usando el
   `code_verifier` recibido de forma segura y valida el ID token con el `nonce` esperado.
3. La app y el backend conservan su sesión/identidad local propia; NeoID se enlaza por
   `(issuer, sub)`. Los tokens de NeoID no se prolongan más allá de lo que la app decida y nunca
   se guardan en `localStorage` ni en logs.
4. Si la app necesita validar tokens localmente (por ejemplo en un backend), puede usar
   `neosdk-oidc` con JWKS; el almacenamiento de credenciales sigue siendo del host (Tink/Keystore,
   sesión cifrada en PostgreSQL, etc.).

## Integración con servicios (NeoServer)

```mermaid
flowchart LR
  APP[Aplicación] --> SDK[neosdk-neoserver]
  SDK -->|base_url + timeout + reintentos| API[NeoServer API]
  API -->|problem+json / version / capabilities| SDK
  APP -->|token delegado de NeoID o credencial futura| SDK
  APP -->|decisión de cache/outbox/conflicto| APP
```

NeoSDK solo aporta el **transporte y el contrato**: endpoint, serialización JSON, errores,
paginación, ETag, capability/version negotiation y reintentos seguros. La aplicación decide qué
datos sincroniza, qué guarda offline, cómo resuelve conflictos y cuándo reintenta en segundo
plano. NeoServer no es requisito para importar `neosdk-neoid`/`neosdk-session`.

Cuando NeoID no ofrece todavía `client_credentials`/introspección, `neosdk-neoid` no inventa una
autenticación máquina-a-máquina: devuelve un error `Unsupported` explícito y documentado. Las
llamadas usan tokens de usuario delegados mientras el caso de uso lo permita.

## Extensibilidad y evolución

- **Features opt-in** en la fachada (`neoid`, `session`, `neoserver`) y crates independientes para
  consumidores que necesiten huella mínima. No hay plugins dinámicos ni reflexión.
- **Capacidades**: cada integración declara `Capability` (NeoServer) y versión de contrato; NeoServer puede
  anunciar las suyas y el cliente falla con `Unsupported` en vez de asumir.
- **Nuevos proveedores OIDC**: `neosdk-oidc` es genérico; el perfil NeoID es una capa adicional.
  Un proveedor como GitHub OIDC de NeoStore puede usar el cliente genérico sin mezclar reglas
  `neoid_organization` ni permisos `permissions`.
- **Nuevos adaptadores de lenguaje**: se implementan contra los contratos HTTP/OIDC y los fixtures
  de conformidad compartidos, nunca mediante traducción automática de tipos Rust ni FFI premature.
- **Compatibilidad**: adiciones de campos/claves son compatibles; cambios de firma pública,
  semántica de errores o comportamiento de seguridad siguen SemVer y la política de deprecación.

## Riesgos y decisiones abiertas

| Riesgo | Mitigación actual | Decisión futura |
|---|---|---|
| Convertir el SDK en un framework de aplicación | API por composición, sin runtime ni almacén obligatorio | Revisar en cada ADR; rechazar módulos que invadan dominio |
| Duplicar `openidconnect`/`jsonwebtoken` con bugs propios | Preferir librerías mantenidas y tests de conformidad | Evaluar `openidconnect` como backend interno si cubre los casos NeoID; no exponer sus tipos |
| Deriva entre lenguajes | Contratos neutrales + fixtures compartidos | ADR antes de publicar el primer adaptador TS/Kotlin |
| Intentar sync/eventos prematuramente | Fuera de fases iniciales | Solo con dos consumidores reales y requisitos escritos |
| Acoplamiento a NeoID 0.x | Perfil aislado en `neosdk-neoid`; capacidades explícitas | Seguir el contrato OIDC público y documentar carencias |
