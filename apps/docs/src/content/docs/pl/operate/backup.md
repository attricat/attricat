---
title: Kopia zapasowa i przywracanie
description: Twórz kopię zapasową bazy danych i magazynu obiektów jednocześnie i ćwicz ich przywracanie.
---

Katalog Attricat przechowywany jest w dwóch miejscach: PostgreSQL zawiera dane i metadane plików, a zasobnik (bucket) S3 zawiera pliki, warianty obrazów, pakiety rozszerzeń, wyniki operacji i zasoby prezentacyjne. Oba miejsca odwołują się do siebie nawzajem, dlatego **twórz ich kopie zapasowe i przywracaj je razem**. Przywrócenie tylko jednego z nich pozostawia rekordy bez plików albo pliki, do których nikt nie może się dostać.

Obraz Attricat nie zawiera `pg_dump`, `pg_restore` ani narzędzi S3. Użyj narzędzi w pasującej wersji z Twojej platformy lub z osobnego kontenera administracyjnego.

## Utwórz kopię zapasową

1. Wstrzymaj zapisy: zatrzymaj API i proces roboczy plików w momencie, który potrafisz wskazać. Samo wstrzymanie ruchu nie wystarczy, ponieważ API wykonuje też operacje rozszerzeń i inne prace w tle.
2. Zapisz skrót obrazu Attricat i czas.
3. Zrzuć bazę danych poleceniem `pg_dump --format=custom` zgodnym z PostgreSQL 18.
4. Wykonaj migawkę całego zasobnika, dopóki zapisy są nadal wstrzymane.
5. Zapisz manifest łączący zrzut z migawką, z sumami kontrolnymi i identyfikatorami migawek lub wersji od Twojego dostawcy. W przypadku zwykłej kopii zasobnika wystarczą sumy kontrolne poszczególnych obiektów.
6. Wznów pracę dopiero wtedy, gdy obie części i manifest są bezpiecznie przechowane.

Jeśli Twój dostawca potrafi wykonać migawki bazy danych i zasobnika w tym samym punkcie zatrzymania, użyj ich zamiast tego.

Przechowuj dane uwierzytelniające w menedżerze sekretów, a nie w poleceniach, logach ani manifeście. Zachowaj `identity_provider_credential_key`, `extension_credential_key` i `two_step_credential_key` tak długo jak kopie, które ich potrzebują: baza przechowuje sekrety klientów, poświadczenia połączeń, sekrety rozszerzeń i sekrety logowania dwuetapowego zaszyfrowane tymi kluczami, więc po przywróceniu bez nich obszary robocze muszą ponownie podać sekrety dostawców tożsamości, każde połączenie i sekret rozszerzenia trzeba skonfigurować od nowa, a każdy, kto korzysta z logowania dwuetapowego, musi je usunąć i skonfigurować ponownie.

## Przećwicz przywracanie

Ćwicz przywracanie co najmniej raz na wydanie, do jednorazowej bazy danych i zasobnika:

1. Utrzymuj środowisko docelowe zatrzymane.
2. Zweryfikuj każdą sumę kontrolną w manifeście.
3. Przywróć bazę danych i zasobnik. Dla innej roli bazy danych użyj `pg_restore --no-owner --no-privileges --exit-on-error`. Zasobnik może mieć nową nazwę: ustaw ją w `S3_BUCKET`.
4. Jeśli wdrożenie korzysta z Redis (`CACHE_BACKEND=redis`), ustaw dla przywróconej kopii inny `CACHE_KEY_PREFIX` albo inną bazę Redis niż we wdrożeniu, z którego pochodzi. Przywrócona baza danych zachowuje identyfikator bufora, więc w przeciwnym razie obie korzystają z tych samych wpisów, a API może przez maksymalnie dobę serwować z bufora dane nowsze niż przywrócona baza danych. Wyczyszczenie Redis (`FLUSHDB`) wystarczy tylko przy przywracaniu w miejsce bazy, którą obsługiwał ten Redis; dopóki źródłowe wdrożenie działa, zapisuje te same wpisy ponownie.
5. Uruchom rolę `migrate` obrazu.
6. Uruchom API i proces roboczy plików na przywróconej parze.
7. Poczekaj na obie kontrole gotowości. Nie sprawdzają one zawartości zasobnika: pusty zasobnik nadal zgłasza gotowość, więc dopiero następny krok pokazuje, że zasobnik został przywrócony.
8. Sprawdź znany rekord, znany przesłany plik i jego wariant obrazu, zasób prezentacji oraz znany wynik operacji rozszerzenia, a następnie uruchom operację rozszerzenia, aby potwierdzić przywrócenie jego pakietu. Wyniki wygasają po 30 dniach, więc starsza kopia może ich nie zawierać.

Próba przywracania to działająca kopia wdrożenia. Nie podłączaj jej do prawdziwego przekaźnika poczty i wyłącz eksporty oraz połączenia rozszerzeń, aby nie mogła sięgać do systemów produkcyjnych.

Jeśli którykolwiek krok się nie powiedzie, pozostaw środowisko docelowe zatrzymane i zbadaj problem. Nigdy nie uruchamiaj produkcyjnie środowiska, w którym przywrócono tylko jedną część.

## Zasady przechowywania, o których warto pamiętać

- **Historia wartości** starsza niż `ATTRIBUTE_VALUE_HISTORY_RETENTION_DAYS` (domyślnie 90) jest usuwana przez regularne czyszczenie w API, które działa przy starcie i domyślnie co minutę.
- **Pliki bez odwołań** są oznaczane jako usunięte, a następnie trwale usuwane po `FILE_DELETE_GRACE_SECONDS` (domyślnie jeden dzień). Aby zachować taki plik, odtwórz odwołanie do niego przed trwałym usunięciem. Nie traktuj okresu karencji jako kopii zapasowej.
- **Wyniki operacji rozszerzeń** są przechowywane przez 30 dni od zakończenia wykonania.
- **Zdarzenia**, które otrzymały już wszystkie procedury obsługi i rozszerzenia, są usuwane po `DOMAIN_EVENT_RETENTION_DAYS` (domyślnie 90 dni). Zdarzenia z niedostarczonym lub nieudanym dostarczeniem pozostają.
- **Wpisy audytu** są przechowywane bezterminowo, chyba że ustawisz `AUDIT_EVENT_RETENTION_DAYS`.

Nie usuwaj ich ręcznie; system zdarzeń od nich zależy. Wszystkie ustawienia retencji opisuje [dokumentacja konfiguracji](/pl/reference/configuration/).
