---
title: Import i eksport CSV
description: Twórz i aktualizuj rekordy z arkusza kalkulacyjnego oraz eksportuj rekordy w tym samym formacie.
---

Rekordy schematu możesz tworzyć i aktualizować z pliku CSV, a także eksportować do pliku CSV, który można zaimportować z powrotem bez zmian. Obie funkcje są w widoku **Przeglądaj**: wybierz schemat i otwórz menu **Akcje**.

Zajmuje się tym [rozszerzenie importu i eksportu CSV](/pl/builders/extensions/#rozszerzenia-w-każdym-obszarze-roboczym). Attricat instaluje je w każdym obszarze roboczym. Jeśli w menu nie ma pozycji CSV, administrator wyłączył je lub usunął albo wdrożenie nie instaluje domyślnych rozszerzeń.

## Eksport rekordów

**Eksportuj do CSV** zapisuje wszystkie rekordy znalezione przez bieżące wyszukiwanie, z jego filtrami, fasetami, zapytaniem i sortowaniem, maksymalnie 50 000 rekordów. Jeśli wyszukiwanie znajduje więcej, zawęź je. Aby zapisać tylko niektóre rekordy, zaznacz je i wybierz **Eksportuj do CSV** w menu **Akcje** zaznaczenia; tej pozycji nie ma, gdy zaznaczone rekordy mają różne rewizje schematu. Plik powstaje w tle i pobiera się, gdy jest gotowy.

Plik ma jedną kolumnę na atrybut, z kodem atrybutu w nagłówku. Kolumna z nagłówkiem `kod@kontekst`, na przykład `name@pl`, zawiera wartości własne danego kontekstu; pojawia się tylko dla kontekstów, które takie wartości mają. Wartości dziedziczone nie są powtarzane.

- Liczby mają kropkę dziesiętną, daty format `RRRR-MM-DD`, a wartości logiczne to `true` lub `false`.
- Wybór zawiera kod opcji.
- Relacja wskazuje każdy powiązany rekord jego kluczem unikalnym, jeśli jego schemat go ma, a w przeciwnym razie etykietą. Kilka powiązanych rekordów jest w osobnych wierszach tej samej komórki, posortowanych według nazwy.
- Tekst zaczynający się od `=`, `+`, `-` lub `@` dostaje na początku `'`, aby arkusz nie potraktował go jako formuły. Import go usuwa.
- Pliki, rekordy własne, wartości generowane i salda nie są eksportowane ani importowane.

Plik jest w UTF-8 ze znacznikiem BOM, dzięki czemu arkusze poprawnie odczytują polskie znaki. Kolumny są rozdzielone średnikami, gdy Twój format liczb używa przecinka dziesiętnego, jak polski, a w przeciwnym razie przecinkami.

## Import pliku

**Importuj z CSV** otwiera okno dialogowe. Import może tworzyć i aktualizować tylko to, na co pozwala Twój dostęp. Swoje importy i ich wyniki znajdziesz później w **Profil → Wykonania rozszerzeń**.

1. **Wybierz plik.** Musi to być tekst UTF-8, do 10 MB i 50 000 wierszy, z nazwami kolumn w pierwszym wierszu. Separatorem może być przecinek, średnik lub tabulator, a wartości w cudzysłowach mogą zawierać separatory i podziały wierszy. Jeśli arkusz zapisał plik w innym kodowaniu, zapisz go ponownie jako **CSV UTF-8**.
2. **Przypisz kolumny.** Każda kolumna jest dopasowywana do atrybutu po nagłówku: kodzie atrybutu lub nazwie atrybutu w dowolnym języku leksykonu, bez względu na wielkość liter i znaki diakrytyczne. Nagłówek taki jak `name@pl` wypełnia kontekst `pl`. Sprawdź dopasowania, wybierz atrybut tam, gdzie go nie znaleziono, a kolumnom, których nie potrzebujesz, ustaw **Nie importuj**.
3. **Istniejące rekordy.** Wybierz **Tylko twórz nowe rekordy** albo klucz unikalny: wiersze, których klucz pasuje do istniejącego rekordu, aktualizują go, a pozostałe tworzą nowe rekordy. Atrybuty klucza muszą mieć kolumnę w kontekście domyślnym.
4. **Sprawdź wiersze.** Attricat sprawdza każdy wiersz tymi samymi regułami co ręczne tworzenie rekordu: typy wartości, schematy, statusy, relacje, klucze unikalne i reguły. Nic nie jest zapisywane. Wynik mówi, ile wierszy utworzy lub zaktualizuje rekordy, i wymienia pierwsze problemy z numerem wiersza i kolumną; **Pobierz wszystkie problemy** zapisuje całą listę. Numery wierszy są takie jak w arkuszu, z nagłówkiem jako wierszem 1.
5. **Importuj.** Wiersze z problemami są pomijane, a pozostałe zapisywane. Import działa w tle, więc możesz zamknąć okno, a duży plik zajmuje kilka minut. Import można zatrzymać; zapisane już rekordy zostają.

### Wartości

- Puste komórki zostawiają wartość bez zmian. Import nigdy nie czyści wartości.
- Liczby mogą mieć przecinek lub kropkę dziesiętną i spacje między tysiącami, na przykład `1 234,5`.
- Daty mogą mieć format `RRRR-MM-DD` lub `DD.MM.RRRR`. Data z godziną wymaga przesunięcia strefy czasowej, na przykład `2026-03-01T10:00:00+01:00`.
- Wartości logiczne to `true`/`false`, `yes`/`no`, `tak`/`nie` oraz `1`/`0`.
- Wybór przyjmuje kod opcji lub jej etykietę.

### Powiązane rekordy

Kolumna relacji wskazuje powiązane rekordy etykietą lub kluczem unikalnym; wybierasz to przy przypisywaniu kolumn. Kilka rekordów wpisz w osobnych wierszach komórki. Wiersz jest odrzucany, gdy nazwa nie pasuje do żadnego rekordu, który możesz odczytać, albo pasuje do kilku; dopasowanie po kluczu zapobiega temu drugiemu. Najpierw importuj rekordy, do których prowadzą relacje, na przykład kategorie przed produktami, które się do nich odwołują.

## Limity

| Limit | Wartość |
| --- | --- |
| Rozmiar pliku | 10 MB |
| Wiersze w pliku | 50 000 |
| Kolumny w pliku | 200 |
| Rekordy w eksporcie | 50 000 |
