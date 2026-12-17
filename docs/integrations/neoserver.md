# Integración con NeoServer

NeoServer es la infraestructura central de servicios, sincronización y comunicación del
ecosistema. En F3 (`0.3.0`, auditado en `0.3.1`) NeoSDK implementa un **cliente de transporte opcional** para su API
versionada; todavía no hay un servicio NeoServer desplegado que fije recursos de negocio. El
contrato de transporte v1 está congelado en
[ADR-0009](../adr/0009-neoserver-client-contract-v1.md) y los recursos concretos se añadirán como
rutas consumidas por cada aplicación sin inventar dominio dentro del SDK.

## Principios

1. **Opcionalidad.** `neosdk-neoserver` es una feature opt-in; ninguna otra parte del SDK depende
   de ella. Una aplicación sin NeoServer funciona igual con `neosdk-neoid`, `neosdk-http` o sin
   SDK.
2. **No es un gateway.** El SDK es un cliente; no proxya tráfico de otras apps ni se interpone en
   el camino de autenticación de NeoID.
3. **Contrato versionado.** El cliente habla una versión mayor de API explícita (`v1`) y tolera
   campos nuevos; las capacidades se anuncian y las no soportadas devuelven `Unsupported`.
4. **La aplicación manda en datos.** Sync, caché offline, cola de cambios y conflictos son
   responsabilidad del dominio de cada producto; el SDK solo aporta transporte, errores y
   primitivas de compatibilidad.
5. **Degradación explícita.** Sin red, timeout o 5xx, el SDK devuelve errores tipados; no bloquea
   la interfaz ni oculta el fallo con reintentos infinitos.

## Arquitectura de comunicación

```mermaid
flowchart LR
  APP[Aplicación / dominio]
  SDK[neosdk-neoserver]
  HTTP[neosdk-http]
  NS[NeoServer API]
  ID[NeoID]

  APP -->|petición de negocio y política| SDK
  SDK --> HTTP
  HTTP -->|HTTPS JSON + version headers| NS
  NS -->|200 / problem+json / capability| HTTP
  APP -->|token delegado de usuario| ID
  APP -->|BearerTokenSource| SDK
```

El cliente se construye con configuración explícita y no lee variables globales:

```rust
use std::sync::Arc;
use neosdk::http::HttpClientConfig;
use neosdk::neoserver::{NeoServerConfig, RetryPolicy};

let config = NeoServerConfig::new("https://server.home.arpa/api")
    .with_api_version("v1")
    .with_http(HttpClientConfig {
        timeout: std::time::Duration::from_secs(10),
        connect_timeout: std::time::Duration::from_secs(3),
        max_response_bytes: neosdk::neoserver::DEFAULT_MAX_RESPONSE_BYTES,
        user_agent_product: "neohub/0.3.1".to_owned(),
        retry: RetryPolicy::default(),
        ..HttpClientConfig::default()
    })
    .with_bearer(Arc::new(host_token_source));
```

`AuthSource` es el tipo de `config.auth`; el ejemplo compilable está en
`examples/neoserver-client/src/main.rs`.

- `base_url` debe ser HTTPS absoluto; HTTP loopback solo con `http.allow_loopback_http = true`
  (desarrollo explícito). `with_http` sustituye todo `HttpClientConfig`, incluido
  `max_response_bytes`; fija `DEFAULT_MAX_RESPONSE_BYTES` si quieres conservar los 2 MiB del
  cliente NeoServer.
- La CA interna del homelab se añade como raíz PEM explícita; nunca se desactiva TLS.
- `User-Agent` incluye nombre/versión de la aplicación (`user_agent_product`) y versión de NeoSDK.
- Cabeceras de correlación (`X-Request-Id`, `traceparent` u otras permitidas por el host) se
  propagan; las cabeceras reservadas del contrato no pueden sobrescribirse.

## Contrato v1 congelado

- **Versión:** cabecera `X-NeoServer-Api-Version: v1` en cada petición. El servidor puede ecoarla
  en la respuesta; si responde otra versión o `GET /capabilities` no anuncia `v1`, el cliente
  devuelve `SdkError::Unsupported { capability: "api_version" }`.
- **Capacidades:** `GET /capabilities` devuelve:

```json
{
  "api_version": "v1",
  "supported_versions": ["v1"],
  "capabilities": [
    { "name": "catalog", "version": 2 }
  ],
  "limits": { "default_page_size": 25, "max_page_size": 100 }
}
```

  `supported_versions` y `limits` son opcionales; los campos desconocidos se aceptan. El cliente
  acepta la versión esperada si coincide con `api_version` o aparece en `supported_versions`
  (sin duplicados ni tokens inválidos). El cliente
  valida el documento (`ServerCapabilities::validate`), cachea la última copia y expone
  `capabilities()`, `supports(name, min_version)` y `require_capability(name, min_version)`.
- **Página por cursor:** `{ "items": [...], "next_cursor": "opaque" | null }`. El cliente no
  interpreta el cursor; `PageRequest { cursor, limit }` valida el límite contra
  `NeoServerConfig.max_page_size` y los límites anunciados en capabilities; `get_page` rechaza
  `next_cursor` vacío, con controles o >2048 bytes como `Protocol(InvalidResponse)`.
- **Concurrencia:** `NeoServerResponse::etag()` devuelve el `ETag`; `NeoServerRequest::if_match` y
  `if_none_match` envían las cabeceras. 409/412 se devuelven como `SdkError::Api` para que el
  dominio decida sin resolución automática.
- **Idempotencia y reintentos:** solo `GET`/`HEAD` se reintentan por defecto. Una mutación se
  reintenta únicamente si el llamante la marca con `idempotent(true)` o aporta
  `idempotency_key(...)` (que envía `Idempotency-Key`). Backoff exponencial con jitter y techo,
  máximo 2 por defecto, timeout global sobre todos los intentos y `Retry-After` (segundos o fecha
  HTTP) respetado hasta 60 s; si el servidor pide más, no se reintenta y se devuelve
  `RateLimited` acotado.
- **Errores:** `application/problem+json` (RFC 9457) se mapea a `SdkError::Api(ProblemDetails)` con
  `type`, `title`, `status`, `detail`, `instance` y extensiones. 401 se mapea a
  `AuthenticationError::TokenRejected(401)`; 429 a `SdkError::RateLimited`.
- **Límites:** 2 MiB por defecto, timeout global/conexión configurables, sin redirecciones (304
  se devuelve como respuesta), sin proxy de entorno y sin TLS inseguro. Se rechazan rutas con
  esquema, `..` (incluido percent encoding), espacios/controles, query/fragmento o que salgan de
  `base_url`; cabeceras gestionadas o sensibles como `Authorization`, `Host`, `Cookie` o
  `Content-Type` están reservadas. La cabecera de versión se valida también en respuestas de
  error.

La versión de API del SDK no equivale a la de NeoServer: el SDK declara qué versión de contrato
soporta y la negociación falla cerrada si el servidor solo ofrece versiones no soportadas.

## Autenticación y análisis máquina-a-máquina

- `AuthSource::None` para endpoints que lo permitan (por ejemplo `GET /capabilities`; si la
  fuente puede no tener token, usa `AuthSource::None` en esas llamadas) o
  `AuthSource::Bearer(Arc<BearerTokenSource>)` con un token delegado del host. El SDK consulta la
  fuente en cada petición, no guarda el token y lo redacta en `Debug`/errores; si la fuente no
  devuelve token se falla con `AuthenticationError::NotAuthenticated` antes de enviar la petición.
- **NeoID 0.x no ofrece `client_credentials`, introspección ni device code** (ver
  [ADR-0004](../adr/0004-neoid-integration.md) y el perfil `neosdk-neoid`). Por tanto no se simula
  una credencial de servicio: `NeoServerClient::client_credentials()` y
  `NeoIdClient::client_credentials()` devuelven `SdkError::Unsupported { capability: "client_credentials" }`.
- Mientras esa carencia persista, NeoServer debe aceptar tokens de usuario delegados emitidos por
  NeoID o una credencial estándar definida en un ADR futuro. No se aceptan secretos embebidos en
  apps móviles/SPA ni HMAC ad hoc inventados por el SDK.

## Conectividad y recuperación de errores

Estados que el host puede derivar de los errores del SDK:

| Situación | Error | Acción esperada del host |
|---|---|---|
| Sin red / DNS / timeout | `Transport` | Informar offline/degradado; no perder datos locales |
| 401 | `Authentication(TokenRejected(401))` | Renovar sesión o pedir permisos; no reintentar en bucle |
| 403/404/409/412/422 | `Api(ProblemDetails)` | Decidir en dominio; no reintentar automáticamente |
| 429/503 con `Retry-After` | `RateLimited`/`Api` | Esperar o programar reintento acotado |
| 5xx transitorio en idempotente | `Api`/`Transport` | Reintento con backoff limitado |
| Capacidad no soportada | `Unsupported` | Deshabilitar función o pedir actualización |

El SDK no mantiene estado de "online/offline" global ni lanza hilos de fondo; el host decide la
programación (por ejemplo WorkManager en Android, tareas programadas en backend).

## Offline-first y sincronización

NeoSDK **no** implementa un motor de sincronización general en las primeras fases. La revisión de
NeoLists demuestra que el offline-first es específico del dominio:

- NeoLists escribe la fila y su operación en una transacción Room, usa un ledger de idempotencia
  `(workspace_id, operation_id)`, `server_seq` monotónico, delta pull con tombstones, retención de
  90 días y reglas de conflicto propias (merge por campo/LWW/borrado).
- NeoStore Android sincroniza un índice F-Droid firmado (`entry.jar`, `index-v2`, diffs
  incrementales), no una API REST genérica.
- Forzar un motor común de CRDT/outbox empobrecería ambos casos y crearía una abstracción
  prematura.

Regla para el futuro: solo se añadirá un módulo `sync` si al menos dos consumidores necesitan el
mismo protocolo y se documentan con ADR:

1. formato de checkpoint/cursor y transacción local;
2. idempotencia y reintentos;
3. política de conflictos (el SDK no debe elegirla por la app);
4. límites de retención y `full_resync_required`;
5. pruebas de partición/caos y presupuesto de almacenamiento.

Hasta entonces, `neosdk-neoserver` ofrece utilidades de transporte (paginación, ETag, lote
idempotente) pero el almacén local y el algoritmo de sync viven en la aplicación.

## Eventos

Fuera de alcance de NeoSDK F1–F4. No habrá bus de eventos, outbox ni webhooks firmados en el SDK
sin un caso de uso aprobado con dos consumidores reales (regla ya vigente en NeoHub H7). Cuando
exista, deberá decidirse:

- si el productor/consumidor es la aplicación o NeoServer;
- firma/verificación de webhooks y rotación de secretos;
- semántica at-least-once, idempotencia y deduplicación;
- retención, replay y aislamiento por organización.

## Pruebas y conformidad

- Servidor simulado Axum en `crates/neosdk-neoserver/tests/` con `problem+json`, versiones y
  capabilities, paginación por cursor, ETag/If-Match/304, `Retry-After`, timeout, límites de
  página, rutas/cabeceras/bearer fail-closed y versiones erróneas en respuestas de error; el
  límite de tamaño de respuesta se cubre en `neosdk-http/tests/client.rs`; tests de reintentos
  solo en `GET`/`HEAD` o mutaciones con `Idempotency-Key` y de no reintento en el resto.
- Tests de configuración: HTTP remoto rechazado, loopback explícito aceptado, versión no soportada
  rechazada, página máxima acotada, token ausente fail-closed y `client_credentials` `Unsupported`.
- Fixtures neutrales en `fixtures/http/neoserver.json` y `fixtures/http/cases.json`, ejecutados
  por `tools/conformance` para futuros adaptadores TS/Kotlin.
- **Validación de dos consumidores (2026-12-17):** NeoHub H7 (`tools/neoserver-validation`,
  `neohub-core::Secret`, feed de actividad con cursor, `If-Match` y `ack` idempotente) y NeoDNS
  (`tools/neoserver-validation`, `neodns-core::Zone`, listado por cursor y `PATCH` con
  `If-Match`/`Idempotency-Key`) compilan contra `neosdk` con `default-features = false` y feature
  `neoserver`, y superan sus tests de contrato v1 contra un servidor Axum simulado. Ambos arneses
  son workspaces independientes fijados al tag publicado `v0.3.1` de NeoSDK. Evidencia de
  ejecución: `cargo test --manifest-path tools/neoserver-validation/Cargo.toml` en ambos
  repositorios.

## Referencias

- [ADR-0005](../adr/0005-neoserver-optional.md)
- [ADR-0009](../adr/0009-neoserver-client-contract-v1.md)
- [Revisión del ecosistema](ecosystem.md)
- [Arquitectura](../architecture/overview.md)
- [Contratos públicos](../architecture/public-api.md)
- [Roadmap](../roadmap.md)
- NeoLists: `docs/adr/0003-outbox-delta-sync.md`, `docs/adr/0004-local-identity-neoid-optional.md`
- NeoStore: `docs/architecture/android-client.md`
