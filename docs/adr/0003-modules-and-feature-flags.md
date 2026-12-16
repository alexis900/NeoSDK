# ADR-0003: Módulos, features opt-in y criterios de extracción

- **Estado:** Aceptado
- **Fecha:** 2026-12-16
- **Decisores:** Responsable de arquitectura del ecosistema Neo

## Contexto

Un SDK monolítico con todas las capacidades obligaría a NeoReader o NeoLists a arrastrar
dependencias de NeoServer, criptografía, OIDC o runtime que no necesitan. Demasiados crates o
trait abstractions sin consumidores también añadirían complejidad prematura.

## Decisión

1. Workspace Rust con módulos con responsabilidad única y dependencias en una sola dirección:
   `core` ← `http` ← `oidc` ← `neoid`; `core` ← `session`; `http`/`core` ← `neoserver`; fachada
   `neosdk` reexporta.
2. La fachada usa **features opt-in**: `neoid` (por defecto), `session` y `neoserver`
   (opt-in). Los consumidores con presupuesto mínimo pueden depender de crates concretos.
3. No hay backend SQL, store de sesión obligatorio ni runtime de plugins; los almacenes son del
   host.
4. **Regla de dos consumidores**: una capacidad solo entra en el SDK si la usan al menos dos
   consumidores reales con el mismo contrato, o es una primitiva de seguridad aislada que evita
   duplicar criptografía/protocolo. Las utilidades que solo usa una aplicación no entran.
5. La allowlist de dependencias internas se verifica con `cargo xtask check-arch` cuando exista
   el workspace.
6. `neosdk-neoserver`, sync, eventos y webhooks son módulos separados y opcionales; el primero
   solo se implementa cuando exista contrato de NeoServer.

## Consecuencias

- Cada aplicación paga solo por lo que importa (huella mínima para NeoReader/NeoLists si no usan
  sesión/NeoServer).
- Las fronteras son explícitas y testeables; una dependencia no permitida rompe CI.
- El SDK crece despacio: las peticiones de módulos nuevos deben justificar consumidores y
  contrato común.

## Referencias

- [Módulos](../architecture/modules.md)
- [Contratos públicos](../architecture/public-api.md)
- [Repositorio](../architecture/repository.md)
