# ADR-0005: NeoServer opcional, contrato versionado y sync fuera del SDK

- **Estado:** Aceptado
- **Fecha:** 2026-12-16
- **Decisores:** Responsable de arquitectura del ecosistema Neo

## Contexto

NeoServer se plantea como infraestructura central de servicios, sincronización y comunicación.
Todavía no hay contrato ni código fuente local de NeoServer. Las aplicaciones tienen necesidades
distintas: NeoLists usa un outbox/delta propio con `server_seq`; NeoStore Android sincroniza un
índice F-Droid firmado; NeoReader es autónomo y no necesita backend. Un motor de sync genérico
sería prematuro y probablemente incorrecto para esos casos.

## Decisión

1. `neosdk-neoserver` es una feature/crate **opt-in**; ningún otro módulo depende de ella.
2. El cliente se define sobre HTTP/JSON versionado, `problem+json` (RFC 9457), capacidades
   anunciadas por el servidor, paginación por cursor, ETag/If-Match, timeouts y reintentos
   acotados solo en operaciones idempotentes o con `Idempotency-Key`.
3. La autenticación es un bearer token opcional delegado del host (normalmente de NeoID); no se
   inventan credenciales de servicio mientras NeoID no las soporte.
4. El SDK no implementa motor de sincronización, outbox, resolución de conflictos, WebSocket/SSE
   como fuente de verdad, bus de eventos ni webhooks en las primeras fases. La aplicación conserva
   su fuente de verdad local y su política de conflictos.
5. Solo se considerará un módulo de sync/eventos si dos consumidores reales necesitan el mismo
   protocolo, con ADR específico que fije cursor/checkpoint, idempotencia, conflictos, retención
   y pruebas de partición.
6. El contrato concreto de NeoServer se incorporará cuando exista y se versionará por separado
   de la versión del SDK.

## Consecuencias

- NeoHub/NeoDNS/NeoStore/NeoLists pueden adoptar NeoID y HTTP sin depender de NeoServer.
- NeoServer puede evolucionar sin bloquear releases del SDK; el cliente falla cerrado con
  `Unsupported` si no coincide la versión/capacidad.
- Las apps offline-first mantienen sus algoritmos específicos y no sufren una abstracción forzada.
- Habrá que escribir tests de contrato cuando NeoServer publique su API; hasta entonces el
  módulo no se implementa (F3).

## Referencias

- [Integración con NeoServer](../integrations/neoserver.md)
- [Revisión del ecosistema](../integrations/ecosystem.md)
- [Roadmap](../roadmap.md)
