# Pillbox Medical Center
1. Na github.com si založ účet a veřejný repozitář `pillbox`.
2. Na Discordu: soukromý kanál > Upravit kanál > Integrace > Webhooky > Nový webhook > Kopírovat URL.
3. V repozitáři: Settings > Secrets and variables > Actions > New repository secret,
   jméno `FEEDBACK_WEBHOOK`, hodnota je zkopírovaná URL.
4. Rozbal zip a celý jeho obsah (i složku `.github`) přetáhni do repozitáře (Add file > Upload files > Commit).
5. Záložka Actions: počkej na zelenou fajfku. Potom v Releases stáhni `pillbox.exe`.
6. Stáhni `ggml-base.bin` z huggingface.co/ggerganov/whisper.cpp a dej ho do složky k `pillbox.exe`.

Nová verze: zvyš `version` v `client/Cargo.toml`. Encyklopedii upravíš v `encyclopedia.json`.
