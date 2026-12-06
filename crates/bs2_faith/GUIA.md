# BioShock 2 Remastered con el movimiento de Faith

Estado: **fase 1** (esqueleto). Lee al jugador, calibra, y mueve con la fisica de Faith sobre un piso plano.
Todavia **no hay colision con el nivel** (fase 2), asi que paredes, bordes y vallas no existen para Faith.

Probado: la logica (config, conversion de ejes/unidades, cadenas de punteros, runner) con tests en Linux.
**No probado**: la parte de Windows (`src/win.rs`) ni nada contra el juego real. Si no compila a la primera,
pasame la salida de `cargo build` y lo arreglo.

## 1. Compilar (Windows)

1. Instala Rust (https://rustup.rs) y las "Build Tools for Visual Studio" (C++).
2. Copia la carpeta `bs2_faith` dentro de `faith-runner-main/crates/` (el workspace la toma sola).
3. En `faith-runner-main`: `cargo build --release -p bs2_faith`
4. Queda `target/release/bs2_faith.dll`. Copiala a la carpeta del juego como `bs2faith.asi`.

Primero fijate si el juego es de 64 bits (Administrador de tareas > Detalles > Plataforma). El codigo asume punteros de 64 bits.
Si es de 32, avisame: hay que compilar para `i686-pc-windows-msvc` y leer punteros de 4 bytes.

## 2. Cargarla en el juego

Usa un ASI loader (por ejemplo Ultimate ASI Loader, de ThirteenAG en GitHub): es un `dll` que se renombra a una
libreria que el juego ya importa (prueba `dinput8.dll`, `version.dll`, `winmm.dll`...) y carga todo `*.asi` de la carpeta.
Pone `bs2faith.asi` y `bs2faith.ini` junto al `.exe`. Solo modo historia, sin online.

## 3. Encontrar las direcciones (Cheat Engine, en TU maquina)

Baja Cheat Engine de cheatengine.org (cuidado con el instalador: rechaza los programas extra).
Abri el juego en modo historia y adjuntalo.

**Posicion (X, Y, Z)**
1. Scan type: *Unknown initial value*, Value type: *Float*. Primer scan.
2. Salta o subi algo (cambia la altura): scan *Increased value* / *Decreased value*; parado quieto: *Unchanged value*. Repeti hasta quedar con pocas direcciones. Esa es la altura.
3. Las otras dos coordenadas suelen estar pegadas, a +4 y +8 bytes o -4 y -8. Camina y confirma.
4. Click derecho > *Find out what accesses this address* > mira que instruccion la toca: ahi esta la estructura del jugador.
5. Para que sobreviva a reiniciar el juego y a cambiar de nivel, hace un *Pointer scan* de esa direccion, reinicia el juego, y filtra los caminos que siguen apuntando bien. Cheat Engine los muestra como `"Bioshock2HD.exe"+0xOFFSET -> 0x.. -> 0x..`.
6. Pasalo al `.ini` asi: `pos_y = 0xOFFSET,0x1A8,0x40` (primer offset desde la base del modulo; los siguientes: leer puntero y sumar).

**Angulos**: igual, pero mirando a izquierda/derecha (yaw) y arriba/abajo (pitch). Puede ser float en grados, float en radianes o un entero (rotador tipo Unreal, 65536 = una vuelta): configuralo en `angle_unit`.

**Fisica del juego**: en modo control el juego sigue intentando moverte. Hay dos salidas: poner a 0 la velocidad (`vel_x/y/z`) o fijar con `lock` la variable del modo de fisica (en motores tipo Unreal suele ser un byte: caminando, cayendo, volando...). Buscala con scan de 1 byte que cambie entre caminar y estar en el aire. Que sea ese valor no es seguro en este juego: hay que comprobarlo.

**Escala** (`unit_scale`): unidades del juego por metro. Mide caminando una distancia conocida, o ajustala hasta que la velocidad que muestra el log (`speed_m_s`) a pie ronde 3-4 m/s al caminar y 6-7 al correr.

## 4. Calibrar con el modo probe

Con `mode = probe`, corre el juego y mira `bs2faith.log`. Cada 0,5 s escribe posicion cruda, posicion en metros, yaw/pitch y velocidad. Caminando recto hacia adelante agrega `heading_minus_yaw_deg`:
- cerca de 0: los angulos estan bien;
- cerca de 180: pone `yaw_offset_deg = 180`;
- cerca de +-90: ajusta `yaw_offset_deg = 90` o `-90`;
- cambia segun hacia donde mires: proba `yaw_sign = -1`.
Si al caminar adelante `pos_y` (altura) cambia, los ejes en `axes` estan mal.

## 5. Modo control

Cuando el log tenga sentido: `mode = control`. Arranca encendido; **F8** lo apaga y prende. Controles: WASD, Espacio, Shift/Ctrl/C, Q (giro 180), F o click izquierdo.
Con `flat_floor = true` hay un piso invisible a la altura donde empezaste, para probar sprint, slide, dodge y coil en llano.

## Lo que falta

- **Fase 2, colision**: implementar `world::Tracer` con la funcion de trazado de cajas del propio juego (hay que encontrarla con Ghidra o x64dbg). Es lo que habilita wallrun, vault y ledges.
- **Fase 3, enganche por frame**: hoy un hilo a 120 Hz compite con el del juego; lo correcto es enganchar la actualizacion del jugador.
- **Camara**: roll al correr por pared, FOV, etc.
- Animaciones de Faith: no, los brazos son los de BioShock.

## Que pasarme

El log del modo probe, el `.ini` y, para la fase 2, texto de Ghidra o x64dbg de la funcion de trazado (nada de subir el juego).
