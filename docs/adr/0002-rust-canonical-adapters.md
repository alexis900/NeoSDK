# ADR-0002: Rust canónico y adaptadores delgados por lenguaje

- **Estado:** Aceptado
- **Fecha:** 2026-12-16
- **Decisores:** Responsable de arquitectura del ecosistema Neo

## Contexto

Los backends de NeoHub, NeoDNS, NeoStore y NeoLists son Rust; NeoReader también es Rust. Hay
consumidores TypeScript (consolas/web) y Kotlin/Android (NeoStore futuro, NeoLists actual) que no
comparten código con el backend. Se podría intentar un núcleo común con FFI o un SDK por
lenguaje; ambas opciones tienen costes altos de complejidad y mantenimiento.

## Decisión

1. **Rust es la implementación canónica** del SDK (edition 2024, MSRV inicial 1.90), alineada con
   el resto de backends y con el ecosistema de tooling (Cargo, `cargo deny`, rustls).
2. Los **contratos de protocolo** (OIDC/OAuth 2.0, HTTP/JSON, `problem+json`, capacidades) y los
   **fixtures de conformidad** son neutrales al lenguaje y la fuente de verdad compartida.
3. Los adaptadores TypeScript o Kotlin serán **delgados y solo cuando exista un consumidor real**:
   pueden usar librerías estándar del ecosistema (por ejemplo Web Crypto/AppAuth/OkHttp) y deben
   pasar los mismos fixtures de conformidad. No se expone FFI/UniFFI ni se traduce Rust a otros
   lenguajes de forma automática en las primeras fases.
4. En apps nativas se prefiere el flujo OIDC público con PKCE en el navegador del sistema y
   canje/validación en backend (patrón de NeoLists); el almacenamiento de credenciales usa el
   mecanismo del host (Tink/Keystore en Android).
5. Las consolas web confidenciales usan el patrón BFF del backend; un SDK TypeScript no debe
   guardar secretos de cliente ni tokens de larga duración en el navegador.

## Consecuencias

- No hay doble mantenimiento de un núcleo FFI ni problemas de empaquetado por plataforma.
- Un adaptador futuro puede reutilizar los vectores de prueba y la documentación de seguridad;
  la paridad de comportamiento se verifica con ellos.
- La API Rust puede usar tipos idiomáticos sin contaminarse con requisitos de otros lenguajes.
- Si un segundo consumidor no-Rust demuestra que necesita más que un cliente HTTP/OIDC delgado,
  se revisa con un ADR y se decide si el adaptador vive en este repo o en uno propio.

## Referencias

- [Arquitectura](../architecture/overview.md)
- [Contratos públicos](../architecture/public-api.md)
- [Revisión del ecosistema](../integrations/ecosystem.md)
