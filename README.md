<div align="center">

<img src="docs/logo.png" alt="Molvi" width="128" />

# Molvi

**Говорите, а Molvi пишет.**<br>
Чёрно-белая диктовка для Windows,<br>
которой не нужен интернет.

<a href="https://github.com/TomiRoba/Molvi/releases/latest"><img alt="Скачать Molvi для Windows" height="56" src="docs/buttons/windows.svg"></a>
<a href="https://t.me/TomiRoba"><img alt="Написать в Telegram" height="56" src="docs/buttons/telegram.svg"></a>

[![версия](https://img.shields.io/github/v/release/TomiRoba/Molvi?style=flat&labelColor=1c1c1f&color=ffffff&label=%D0%B2%D0%B5%D1%80%D1%81%D0%B8%D1%8F&logo=github&logoColor=ffffff)](https://github.com/TomiRoba/Molvi/releases/latest)
[![загрузки](https://img.shields.io/github/downloads/TomiRoba/Molvi/total?style=flat&labelColor=1c1c1f&color=ffffff&label=%D0%B7%D0%B0%D0%B3%D1%80%D1%83%D0%B7%D0%BA%D0%B8&logo=icloud&logoColor=ffffff)](https://github.com/TomiRoba/Molvi/releases)
[![платформа](https://img.shields.io/badge/%D0%BF%D0%BB%D0%B0%D1%82%D1%84%D0%BE%D1%80%D0%BC%D0%B0-Windows%2010%2B-ffffff?style=flat&labelColor=1c1c1f)](https://github.com/TomiRoba/Molvi/releases/latest)
[![Rust](https://img.shields.io/badge/%D1%8F%D0%B7%D1%8B%D0%BA-Rust-ffffff?style=flat&labelColor=1c1c1f&logo=rust&logoColor=ffffff)](https://github.com/TomiRoba/Molvi)
[![лицензия](https://img.shields.io/github/license/TomiRoba/Molvi?style=flat&labelColor=1c1c1f&color=ffffff&label=%D0%BB%D0%B8%D1%86%D0%B5%D0%BD%D0%B7%D0%B8%D1%8F)](LICENSE)

---

![Диктовка в любой программе, пять последних записей, громкость каждого приложения, работа без интернета](docs/cards.webp)

</div>

## ✨ Что умеет

- 🎙️ **Пишет голосом в любой программе**: нажмите `Ctrl + Пробел`, говорите, и текст появится там, где стоит курсор.
- ✋ **Работает без интернета**: речь распознаётся на вашем компьютере и никуда не отправляется.
- 🏝️ **Островок** вверху экрана показывает, что вас слышно: по одному слову, а не всем текстом.
- 🌍 **Сам определяет язык.** Русский, английский и украинский уже внутри, остальные скачиваются по желанию, всего 73.
- 🕘 **Пять последних записей** всегда под рукой: нажмите, и текст скопируется.
- 🎚️ **Громкость каждого приложения** по правому щелчку на значке в трее.
- 🪶 **Лёгкая**: установщик 44 МБ вместе с моделями речи.
- ⬛ Чёрно-белая.
- 🔄 Сама находит новые версии.
- 📖 Бесплатно, с открытым кодом.

<details>
<summary><b>Все возможности подробно</b></summary>

- **Два способа диктовать.** Держите клавиши и говорите или нажмите коротко: запись включится до следующего нажатия. `Esc` отменяет.
- **Своё сочетание клавиш** и выбор микрофона в настройках.
- **Рядом с Handy.** Если он запущен, `Ctrl + Пробел` занято им, и Molvi временно слушает `Ctrl + Alt + Пробел`.
- **Другие языки.** Услышав незнакомый язык, Molvi предложит скачать его модель (30–40 МБ). В одной записи распознаётся один язык.
- **Значок в трее** показывает, что идёт запись. Левый щелчок открывает окно, правый громкость.
- **Громкость.** Ползунок есть у каждого приложения, щелчок по его значку выключает звук. Щелчок по названию устройства переключает звук на него.
- **Буфер обмена** после вставки текста возвращается к прежнему содержимому.
- **Память.** Около 65 МБ во время работы; через три минуты без диктовки модель выгружается, и остаётся около 5 МБ. Ещё примерно 80 МБ занимает WebView2, который рисует окна.
- **Запуск вместе с Windows** включается в настройках.

</details>

## 📥 Установка

Нужна 64-битная Windows 10 или 11. Проверено на Windows 11.

1. Скачайте `Molvi_…_x64-setup.exe` из [последнего релиза](https://github.com/TomiRoba/Molvi/releases/latest) и запустите.
2. Выберите папку. Права администратора не нужны, если в неё можно записывать.
3. Поставьте курсор туда, где нужен текст, нажмите `Ctrl + Пробел` и говорите.

У установщика нет платной подписи, поэтому Windows может показать предупреждение SmartScreen. Нажмите «Подробнее», затем «Выполнить в любом случае».

Если в системе нет WebView2, установщик скачает его сам, для этого нужен интернет. В Windows 11 он уже есть.

## 🔒 Приватность

- Звук и текст не покидают компьютер.
- В сеть Molvi выходит только за обновлениями и моделями языков, которые вы решили скачать. Автообновление можно выключить.
- Обновления подписаны: чужой файл программа не установит.

## 🛠️ Как это устроено

Rust и [Tauri 2](https://tauri.app). Окна рисует WebView2, который уже есть в Windows, поэтому свой браузер внутри не нужен. Речь распознаёт [TinyASR](https://github.com/dkaraush/tinyasr), паузы находит Silero VAD.

<details>
<summary><b>Сборка</b></summary>

Нужны Rust `stable-x86_64-pc-windows-gnu`, Node.js, Python и [w64devkit](https://github.com/skeeto/w64devkit) в `.tools/w64devkit`.

```sh
npm install
sh tools/build.sh      # установщик
sh tools/dev-build.sh  # быстрая проверочная сборка, звук берётся из файла MOLVI_TEST_WAV
cargo test
```

Название меняется в `src-tauri/tauri.conf.json` (`productName`), знак в `src-tauri/icons/icon.svg`, `src-tauri/src/mark.rs` и `ui/bars.js`.

</details>

## 📜 Лицензия

[MIT](LICENSE). TinyASR распространяется по Apache-2.0, Silero VAD по MIT. Все сторонние компоненты: [THIRD-PARTY.md](THIRD-PARTY.md).
