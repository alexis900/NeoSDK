# ADR-0007: Versionado, compatibilidad, distribución y release

- **Estado:** Aceptado
- **Fecha:** 2026-12-16
- **Decisores:** Responsable de arquitectura del ecosistema Neo

## Contexto

Varias aplicaciones consumirán NeoSDK en momentos distintos y algunas permanecerán en versiones
antiguas por periodos largos. Sin una política clara, un cambio de firma o de seguridad rompería
consumidores o dejaría versiones inseguras sin saberse. El ecosistema usa SemVer y tags `vX.Y.Z`
en sus proyectos.

## Decisión

1. **Semantic Versioning** con versión única de workspace Rust y `CHANGELOG.md` Keep a Changelog:
   `0.0.x` interno, `0.x.0` hitos funcionales (pueden romper con aviso/migración), `1.0.0` API
   estable. Tags `vX.Y.Z` y releases desde `main` con notas.
2. **MSRV declarada** y probada en CI; subirla se documenta. Toolchain fijada en repo (Rust 1.90
   inicial, edition 2024).
3. **API pública estable** en la fachada y crates públicos; tipos internos no se filtran y de
   terceros solo las excepciones contractuales `url::Url` y `serde_json::Value` (fijadas por la
   versión del workspace). Añadir campos a DTOs de salida es compatible; cambiar semántica de seguridad/errores
   o retirar API exige versión mayor, ADR y periodo de deprecación (un release menor mínimo, dos
   cuando sea posible).
4. **Versiones de contrato separadas**: versión del SDK Rust, versión del perfil OIDC/NeoID
   soportado y versión de API de NeoServer se documentan por separado; el SDK falla cerrado ante
   versiones/capacidades no soportadas.
5. **Distribución**: crates.io (previa verificación de nombres) o registro interno del ecosistema,
   tags de Git y docs.rs/rustdoc; consumidores fijan versión SemVer y lockfile. No se consume una
   rama móvil ni un submódulo editable. Ejemplos fijados al release.
6. **Publicación solo desde CI** en tag verificado, con permisos mínimos y sin secretos en el
   repo; `cargo semver-checks` queda previsto antes de retirar APIs o en 1.0 cuando esté en CI.
7. Si en el futuro hay paquetes TypeScript/Kotlin, tendrán su propio registro y versión, y
   declararán la versión de contrato/`neosdk` compatible y sus fixtures de conformidad.

## Consecuencias

- Los consumidores pueden actualizar con expectativas claras y planificar migraciones.
- `0.x` es explícitamente inestable: los consumidores deben fijar versión exacta o rango acotado
  y leer CHANGELOG.
- La publicación requiere proceso de release documentado y revisión de seguridad cuando aplique.

## Referencias

- [Desarrollo](../development.md)
- [Roadmap](../roadmap.md)
- [Repositorio](../architecture/repository.md)
