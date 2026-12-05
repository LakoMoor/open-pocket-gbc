// Display strings only. Keep the existing English labels in the USB settings
// protocol, and leave filenames in their original form.
static const struct { const char *en, *ru; } russian_menu[] = {
    {"Menu", "Меню"}, {"Game", "Игра"}, {"Resume", "Продолжить"},
    {"Library", "Библиотека"}, {"Recent", "Недавние"}, {"Favorites", "Избранное"},
    {"Play", "Играть"}, {"Random Game", "Случайная игра"},
    {"Sort Games", "Сортировка"}, {"Name", "Имя"}, {"Storage", "Порядок записи"},
    {"Recently Played", "По запуску"}, {"Add Favorite", "В избранное"},
    {"Remove Favorite", "Убрать из избранного"}, {"No favorites", "Нет избранного"},
    {"Internal Flash", "Внутренняя память"}, {"Flash", "Память"}, {"SD Card", "Карта SD"},
    {"Cartridge", "Картридж"}, {"System", "Система"}, {"Model", "Модель"},
    {"ROM", "ПЗУ"}, {"Mapper", "Маппер"}, {"Battery", "Батарейка"}, {"Save RAM", "Память игры"},
    {"Yes", "Да"}, {"No", "Нет"}, {"Ready", "Готово"}, {"No card", "Нет карты"},
    {"Play Time", "Время игры"}, {"Playing", "Запущена"},
    {"Save Game", "Сохранить"}, {"Reset Game", "Перезапуск"}, {"Restart game?", "Перезапустить игру?"},
    {"A Restart   B Cancel", "А Пуск   B Отмена"}, {"Saved", "Сохранено"},
    {"Game Speed", "Скорость игры"}, {"Normal", "Обычная"}, {"Fast 2x", "Быстро 2x"},
    {"Slow 0.5x", "Медленно 0.5x"}, {"Screenshot", "Снимок экрана"}, {"Cheats", "Читы"},
    {"Add Code", "Добавить код"}, {"Edit Code", "Изменить код"}, {"Delete Code", "Удалить код"},
    {"Enabled", "Включено"}, {"Active patches", "Активные коды"},
    {"Record Input Movie", "Запись кнопок"}, {"Play Input Movie", "Повтор кнопок"},
    {"Save State", "Сделать снимок"}, {"Load State", "Загрузить снимок"},
    {"Rewind", "Перемотка"},
    {"State saved", "Снимок сохранён"}, {"State loaded", "Снимок загружен"},
    {"Snapshot busy", "Снимок выполняется"}, {"Snapshot timed out", "Нет ответа от FPGA"},
    {"Invalid snapshot", "Снимок повреждён"},
    {"Input Movies", "Повторы"}, {"No recordings", "Нет записей"},
    {"Record an input movie first", "Сначала сделайте запись"}, {"SD card unavailable", "SD-карта недоступна"},
    {"Display", "Экран"}, {"Audio", "Звук"}, {"Controls", "Управление"},
    {"Power", "Питание"}, {"Tools", "Инструменты"}, {"Info", "Сведения"},
    {"Sleep", "Сон"}, {"Sleep Now", "Режим сна"},
    {"Display Mode", "Фильтр экрана"}, {"DMG Palette", "Палитра DMG"},
    {"GBC Colors", "Цвета GBC"}, {"Corrected", "Коррекция"}, {"Raw", "Исходные"},
    {"Original", "Оригинал"}, {"Pixel Grid", "Сетка"}, {"Scanlines", "Строки"},
    {"Gray", "Серая"}, {"Green", "Зелёная"}, {"Light", "Светлая"}, {"Amber", "Янтарная"},
    {"Pocket Gray", "Pocket серая"}, {"Custom (SD)", "Своя (SD)"}, {"Reload SD Palette", "Загрузить палитру"},
    {"On", "Вкл"}, {"Off", "Выкл"}, {"LCD Scaling", "Масштаб LCD"},
    {"Fit", "Вписать"}, {"Crop", "Обрезать"}, {"LCD Backlight", "Подсветка LCD"},
    {"LCD Crop Position", "Область LCD"}, {"Center", "Центр"}, {"Top", "Верх"}, {"Bottom", "Низ"},
    {"LCD Off In Play", "Гасить LCD в игре"}, {"LCD Auto-Dim", "Затемнение LCD"},
    {"LCD Frame Rate", "Частота LCD"}, {"HDMI Output", "Выход HDMI"},
    {"HDMI Scale", "Масштаб HDMI"}, {"TV Safe Area", "Поля телевизора"},
    {"Grid Strength", "Сила сетки"}, {"Scanline Strength", "Сила строк"},
    {"Standard", "Обычный"}, {"Smaller", "Меньше"}, {"Dark", "Тёмный"},
    {"Debug Overlay", "Диагностика"}, {"Test Pattern", "Тест экрана"},
    {"Volume", "Громкость"}, {"Mute", "Без звука"}, {"Speaker", "Динамик"},
    {"Speaker Signal", "Сигнал динамика"}, {"Speaker Boost", "Усиление"},
    {"Channel Mix", "Микс каналов"}, {"Stereo", "Стерео"}, {"Mono", "Моно"}, {"Narrow", "Узкое стерео"},
    {"Menu Sounds", "Звуки меню"}, {"Test L / R", "Тест Л / П"},
    {"Swap A / B", "Поменять A / B"}, {"Menu Shortcut", "Сочетание меню"},
    {"Link Port", "Порт Link"}, {"Theme", "Тема"}, {"Language", "Язык"},
    {"English", "Английский"}, {"Russian", "Русский"}, {"Autosave", "Автосохранение"},
    {"Save Notifications", "Уведомления"}, {"Start-up", "При включении"}, {"Last Game", "Последняя игра"},
    {"Home Screen", "Заставка"}, {"Fast Boot ROM", "Быстрый запуск"},
    {"Skip Home Intro", "Пропуск заставки"}, {"Attract Mode", "Демо-режим"},
    {"Reset Settings", "Сброс настроек"}, {"System Update", "Обновление"},
    {"Install Firmware", "Записать прошивку"}, {"Install Bitstream", "Записать битстрим"},
    {"Install Now", "Установить"}, {"Firmware", "Прошивка"}, {"FPGA Bitstream", "Битстрим FPGA"},
    {"Sleep Timer", "Таймер сна"}, {"Board LEDs", "Светодиоды"}, {"Preset", "Профиль"},
    {"SDRAM Power-Down", "Экономия SDRAM"}, {"Menu CPU Polling", "Частота опроса"},
    {"Screenshots", "Снимки"}, {"Print Album", "Альбом печати"}, {"Photos on SD", "Фото на SD"},
    {"Virtual Printer", "Принтер"}, {"Last Print", "Последняя печать"}, {"Photo Gallery", "Галерея"},
    {"Write to Cartridge", "Записать картридж"}, {"Erase Cartridge", "Стереть картридж"},
    {"Copy to Internal Flash", "Копия в память"}, {"Delete from Flash", "Удалить из памяти"},
    {"Loading", "Загрузка"}, {"No games", "Нет игр"}, {"Empty", "Пусто"},
    {"No games in this folder", "В этой папке нет игр"},
};

static const char *menu_text(const char *text) {
    if (!set.language) return text;
    for (unsigned i = 0; i < sizeof russian_menu / sizeof russian_menu[0]; i++) {
        if (strcmp(text, russian_menu[i].en)) continue;
        static char buffers[8][48];
        static unsigned next;
        char *out = buffers[next++ & 7];
        unsigned count = 0;
        const unsigned char *in = (const unsigned char *)russian_menu[i].ru;
        while (*in && count < sizeof buffers[0] - 1) {
            unsigned c = *in++;
            if (c >= 0xc0 && *in) {
                unsigned u = ((c & 31) << 6) | (*in++ & 63);
                c = u >= 0x410 && u <= 0x44f ? u - 0x350 : u == 0x401 ? 0xa8 : u == 0x451 ? 0xb8 : '?';
            }
            out[count++] = (char)c;
        }
        out[count] = 0;
        return out;
    }
    return text;
}
