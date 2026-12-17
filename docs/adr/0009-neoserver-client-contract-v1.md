# ADR-0009: Contrato inicial v1 del cliente NeoServer

- **Estado:** Aceptado
- **Fecha:** 2026-12-17
- **Decisores:** Responsable de arquitectura del ecosistema Neo

## Contexto

El roadmap F3 exige un cliente opcional para NeoServer con versionado, capacidades,
`problem+json`, paginación por cursor, concurrencia optimista y reintentos idempotentes. No hay
todavía un servicio NeoServer desplegado que fije los recursos de negocio, pero el contrato de
transporte puede congelarse sin inventar dominios de aplicación.

## Decisión

1. La versión de contrato soportada por `neosdk-neoserver 0.3.0` es `v1`, enviada en la cabecera
   `X-NeoServer-Api-Version` del cliente y ecoada opcionalmente por el servidor. La negociación
   falla cerrada con `SdkError::Unsupported { capability: "api_version" }` si el servidor no
   anuncia `v1` en `GET /capabilities` o responde con otra versión.
2. `GET /capabilities` devuelve un objeto JSON con `api_version`, `supported_versions`
   (opcional), `capabilities` (`[{ "name": "...", "version": N }]`) y `limits`
   (`default_page_size`, `max_page_size`, opcionales). Los campos desconocidos se aceptan; los
   límites o versiones de capacidad inválidos producen error de protocolo.
3. Los listados usan el sobre `{ "items": [...], "next_cursor": "..." | null }`. El cursor es
   opaco para el cliente; `PageRequest` envía `cursor` y `limit` y valida el límite frente a la
   configuración local.
4. Las cabeceras de correlación (`X-Request-Id`), concurrencia (`ETag`, `If-Match`,
   `If-None-Match`) y idempotencia (`Idempotency-Key`) forman parte del contrato de transporte.
   El SDK no resuelve conflictos 409/412 ni reintenta mutaciones sin marca explícita de
   idempotencia.
5. Los errores usan `application/problem+json` (RFC 9457); el cliente expone
   `SdkError::Api(ProblemDetails)`, mapea 401 a `AuthenticationError::TokenRejected(401)` y 429 a
   `SdkError::RateLimited`.
6. La autenticación es un bearer token delegado por el host (`BearerTokenSource`) o `AuthSource::None`.
   NeoID 0.x no ofrece `client_credentials` ni una credencial máquina-a-máquina estándar; el SDK
   devuelve `SdkError::Unsupported { capability: "client_credentials" }` en lugar de simularla.
7. Los recursos concretos de negocio (catálogo, organizaciones, etc.) no se fijan en este ADR:
   los consumidores usan `NeoServerClient::request`/`get_page` sobre rutas relativas a `base_url`
   y validan capacidades antes de usarlas.

## Consecuencias

- Cualquier cambio incompatible de cabeceras, sobre de página, documento de capacidades o
  semántica de errores exige nueva versión mayor de contrato y actualización del ADR.
- Los cambios aditivos (campos nuevos, capacidades nuevas) son compatibles y se ignoran si el
  cliente no los conoce.
- Sync, outbox, eventos y resolución de conflictos siguen fuera del SDK; el cliente solo aporta
  transporte, errores tipados y primitivas de compatibilidad.
- El contrato fue validado por dos consumidores potenciales el 2026-12-17: los arneses
  `tools/neoserver-validation` de NeoHub (H7) y NeoDNS compilan sus tipos de dominio contra la
  feature `neoserver` y superan el contrato v1 contra servidores simulados.

## Referencias

- [ADR-0005](0005-neoserver-optional.md)
- [Integración con NeoServer](../integrations/neoserver.md)
- [Roadmap](../roadmap.md)
