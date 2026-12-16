# Integración con NeoServer

NeoServer es la infraestructura central de servicios, sincronización y comunicación del
ecosistema. En la revisión local de 2026-12-16 no hay un repositorio fuente de NeoServer; por
tanto este documento define el **contrato de consumo** y los límites del SDK, no una
especificación inventada del servidor. Los endpoints, recursos y protocolos concretos se fijarán
en el ADR/contrato de NeoServer cuando esté disponible.

## Principios

1. **Opcionalidad.** `neosdk-neoserver` es una feature opt-in; ninguna otra parte del SDK depende
   de ella. Una aplicación sin NeoServer funciona igual con `neosdk-neoid`, `neosdk-http` o sin
   SDK.
2. **No es un gateway.** El SDK es un cliente; no proxya tráfico de otras apps ni se interpone en
   el camino de autenticación de NeoID.
3. **Contrato versionado.** El cliente habla una versión mayor de API explícita y tolera campos
   nuevos; las capacidades se anuncian y las no soportadas devuelven `Unsupported`.
4. **La aplicación manda en datos.** Sync, caché offline, cola de cambios y conflictos son
   responsabilidad del dominio de cada producto; el SDK solo aporta transporte, errores y
   primitivas de compatibilidad.
5. **Degradación explícita.** Sin red, timeout o 5xx, el SDK devuelve errores tipados; no bloquea
   la interfaz ni oculta el fallo con reintentos infinitos.

## Arquitectura de comunicación

```mermaid
flowchart LR
  APP[Aplicación / dominio]
  SDK[Neosdk-neoserver]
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
NeoServerConfig {
    base_url: "https://server.home.arpa/api",
    api_version: "v1",
    timeout: 10s,
    connect_timeout: 3s,
    retry: RetryPolicy::default(),
    auth: AuthSource::None | AuthSource::Bearer(provider),
}
```

- `base_url` debe ser HTTPS absoluto; HTTP loopback solo en desarrollo explícito.
- La CA interna del homelab se añade como raíz PEM explícita; nunca se desactiva TLS.
- `User-Agent` incluye nombre/versión de la aplicación y versión de NeoSDK.
- Cabeceras de correlación (`X-Request-Id`, `traceparent` si el host lo aporta) se propagan.

## Cliente API: reglas previstas

| Aspecto | Regla del SDK |
|---|---|
| Serialización | JSON con `serde`/equivalentes; rechazo de tamaños por encima del límite (por defecto 2 MiB, configurable por llamada) |
| Errores | `application/problem+json` (RFC 9457) mapeado a `SdkError::Api(ProblemDetails)` con `type`, `title`, `status`, `detail`, `instance`; nunca se registra el cuerpo entero si puede contener PII |
| Paginación | Cursor opaco del servidor; el cliente no interpreta su contenido, solo `next_cursor` y límite máximo acordado |
| Concurrencia | `ETag`/`If-Match` helpers; conflicto 409/412 se devuelve al dominio sin resolver automáticamente |
| Reintentos | Solo `GET`/`HEAD` y operaciones idempotentes o con `Idempotency-Key`; backoff exponencial con jitter y techo; respeta `Retry-After` en 429/503; máximo configurable (por defecto 2) |
| Timeouts | Global y de conexión; una llamada cancelada no deja tareas colgadas |
| Circuit breaker | No en el núcleo inicial; el host puede envolver el cliente. Se evalúa si hay métricas reales |
| Autenticación | `AuthSource::None` o bearer token delegado de NeoID mediante trait/closure del host; no almacena tokens |
| Compatibilidad | Header de versión de contrato; aceptación de campos JSON desconocidos; deprecaciones anunciadas por cabecera/`problem+json` y CHANGELOG de NeoServer |

La versión de API del SDK no equivale a la de NeoServer: el SDK declara qué versión de contrato
soporta y la negociación falla cerrada si el servidor solo ofrece versiones no soportadas.

## Capacidades y evolución

- `GET /capabilities` (o mecanismo que defina NeoServer) devuelve pares
  `{ "name": "catalog", "version": 2 }` y límites efectivos.
- El cliente expone `capabilities()` y `supports(Capability)`; si una operación requiere una
  capacidad ausente, devuelve `SdkError::Unsupported` con el nombre y la versión mínima.
- Los cambios aditivos son compatibles; retirar campos o cambiar su significado requiere nueva
  versión mayor de API y periodo de solapamiento documentado.
- El SDK no usa descubrimiento implícito no autenticado salvo el endpoint de capacidades; la URL
  base es configuración explícita.

## Conectividad y recuperación de errores

Estados que el host puede derivar de los errores del SDK:

| Situación | Error | Acción esperada del host |
|---|---|---|
| Sin red / DNS / timeout | `Transport` | Informar offline/degradado; no perder datos locales |
| 401/403 | `Authentication`/`Authorization` | Renovar sesión o pedir permisos; no reintentar en bucle |
| 404/409/412/422 | `Api(ProblemDetails)` | Decidir en dominio; no reintentar automáticamente |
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

Hasta entonces, `neosdk-neoserver` puede ofrecer utilidades de transporte (paginación, ETag,
lote idempotente) pero el almacén local y el algoritmo de sync viven en la aplicación.

## Eventos

Fuera de alcance de NeoSDK F1–F4. No habrá bus de eventos, outbox ni webhooks firmados en el SDK
sin un caso de uso aprobado con dos consumidores reales (regla ya vigente en NeoHub H7). Cuando
exista, deberá decidirse:

- si el productor/consumidor es la aplicación o NeoServer;
- firma/verificación de webhooks y rotación de secretos;
- semántica at-least-once, idempotencia y deduplicación;
- retención, replay y aislamiento por organización.

## Pruebas previstas

- Servidor simulado con `problem+json`, versiones/capacidades, paginación por cursor, ETag y
  `Retry-After`; tests de reintentos solo en idempotentes y de no reintento en mutaciones.
- Tests de configuración: HTTP en producción rechazado, CA interna aceptada, TLS inválido
  rechazado, timeout y tamaño máximo.
- Contratos neutrales en `fixtures/http/` para futuros adaptadores TS/Kotlin.

## Referencias

- [Revisión del ecosistema](ecosystem.md)
- [Arquitectura](../architecture/overview.md)
- [Contratos públicos](../architecture/public-api.md)
- [Roadmap](../roadmap.md)
- NeoLists: `docs/adr/0003-outbox-delta-sync.md`, `docs/adr/0004-local-identity-neoid-optional.md`
- NeoStore: `docs/architecture/android-client.md`
