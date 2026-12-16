# ADR-0008: Repositorio único, estructura, CI y licencia

- **Estado:** Aceptado
- **Fecha:** 2026-12-16
- **Decisores:** Responsable de arquitectura del ecosistema Neo

## Contexto

NeoSDK tiene varios módulos Rust que se versionan juntos y deben mantener fronteras y pruebas de
conformidad compartidas. A la vez, las aplicaciones consumidoras viven en repositorios separados
con su propio ciclo de vida y no deben convertirse en un monorepo de facto. La documentación del
ecosistema es en español y la identidad visual usa el azul Neo `#1f5fa8` con un símbolo geométrico.

## Decisión

1. **Repositorio único** `NeoSDK` con workspace Rust (crates `neosdk-core`, `neosdk-http`,
   `neosdk-oidc`, `neosdk-neoid`, `neosdk-session`, `neosdk-neoserver`, fachada `neosdk`),
   `fixtures/`, `tools/conformance`, `examples/`, `docs/` y `docs/adr/`.
2. Las aplicaciones **no** se mueven aquí ni se consume NeoSDK como submódulo editable; se
   consume como dependencia versionada. No se duplica NeoUI ni componentes visuales; solo se
   mantiene el logo/identidad en `docs/assets/` para la documentación.
3. Trabajo con issue primero, rama por tarea, Conventional Commits, PR pequeño y CHANGELOG en
   `[Unreleased]`; documentación viva y ADR para decisiones de arquitectura/seguridad/contrato.
4. **CI** en GitHub Actions: `fmt --check`, `clippy -D warnings`, tests, fixtures/conformance,
   `xtask check-arch`, `cargo deny check`, `cargo doc` sin warnings y compilación de ejemplos.
   Acciones fijadas por SHA, permisos mínimos, sin secretos en logs; publicación solo en tags
   desde CI.
5. **Licencia Apache-2.0** para el código y la documentación del SDK; contribuciones bajo esos
   términos. Los fixtures usan claves y secretos de prueba ficticios, nunca material real.
6. Idioma: documentación y textos de producto en español; identificadores, tipos, tablas y código
   en inglés.
7. La estructura se crea de forma incremental (F1 en adelante); no se añaden directorios vacíos
   ni pipelines decorativos sin código que los justifique.

## Consecuencias

- Los cambios de módulos y su CI están coordinados en un solo lugar.
- Cada aplicación conserva autonomía de release y despliegue.
- El coste de entrada de un contribuidor es bajo: un repo, un toolchain y puertas claras.

## Referencias

- [Repositorio](../architecture/repository.md)
- [Desarrollo](../development.md)
- [Licencia](../../LICENSE)
