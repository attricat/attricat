---
title: Przeglądanie rekordów
description: Znajduj rekordy za pomocą wyszukiwania, filtrów, faset relacji i sortowania, a następnie zapisuj i udostępniaj wyniki.
---

**Przeglądarka rekordów** wyświetla rekordy jednego schematu naraz albo podgląd wszystkich schematów i pozwala zawęzić je zapytaniem wyszukiwania, filtrami atrybutów i fasetami relacji.

## Wybierz, co chcesz przeglądać

Wybierz schemat z selektora, w którym wpisanie fragmentu nazwy lub kodu zawęża listę, lub ze skrótu na pasku bocznym. Dopóki administrator nie skonfiguruje skrótów, pasek boczny i pulpit pokazują wszystkie schematy, które możesz odczytać. **Szukaj** w nawigacji lub Ctrl+K (⌘K) otwiera paletę, która przechodzi do strony lub schematu, zaczyna nowy rekord albo szuka wpisanego tekstu we wszystkich rekordach. Administratorzy obszaru roboczego decydują, które schematy pojawiają się jako skróty na pasku bocznym, i mogą grupować je w sekcje. Sekcje są początkowo zwinięte; wybierz nazwę sekcji, aby ją rozwinąć, co zwija sekcję rozwiniętą wcześniej. Przeglądarka zapamiętuje ostatnio rozwiniętą sekcję.

### Pulpit

**Pulpit** otwiera się po zalogowaniu, chyba że otwierano inną stronę, na przykład tę, na której wygasła sesja. Wybierz logo Attricat na górze nawigacji, aby do niego wrócić. Obszar **Skróty** wyświetla na nim te same skróty w postaci kart pogrupowanych w sekcje; skróty spoza sekcji są na końcu, w grupie **Poza sekcjami**. Wybierz kartę, aby otworzyć jej schemat w przeglądarce rekordów. Karta pokazuje też, kiedy ostatnio wyświetlono tam jej schemat; ta informacja jest zapamiętywana dla Ciebie tylko w tej przeglądarce internetowej. Widzisz tylko skróty dostępne dla Twoich ról. Wpisz tekst w polu **Filtruj skróty**, aby zawęzić karty według nazwy schematu lub sekcji; pasująca sekcja zachowuje wszystkie swoje skróty.

Wybierz **Wszystkie schematy**, aby zobaczyć osobną sekcję dla każdego schematu z pierwszymi pięcioma pasującymi rekordami. Zapytanie wyszukiwania dotyczy wszystkich schematów, a schematy bez dopasowań lub takie, do których pól zapytanie nie pasuje, są pomijane. Wybierz **Pokaż wszystkie** lub nagłówek kolumny, aby otworzyć dany schemat. Przeglądarka zapamiętuje w karcie przeglądarki ostatnio otwarty schemat, dopóki ponownie nie wybierzesz **Wszystkie schematy**.

Schematy, których rekordy należą do innego rekordu, na przykład pozycje zamówienia, mogą zostać ukryte na liście i w przeglądzie przez osobę tworzącą schemat. Wybierz **Pokaż wszystkie schematy** na końcu listy, aby zobaczyć także je; zapytanie wyszukiwania w widoku **Wszystkie schematy** je obejmuje.

Selektor **Zakres wersji** określa, które wersje schematu widzisz:

- **Aktualny** (domyślnie) pokazuje rekordy w najnowszej opublikowanej wersji. Jeśli istnieją starsze rekordy, komunikat informuje, ile z nich jest ukrytych, i zawiera link do nich.
- Konkretna starsza **Wersja** pokazuje tylko rekordy przypięte do tej wersji.
- **Wszystkie wersje** pokazuje wszystko. Dodaj kolumnę **Schemat** i posortuj według niej, aby zobaczyć najpierw najstarsze rekordy. Zobacz [Wersje i migracja](/pl/builders/revisions/).

## Wyszukiwanie

Wpisz tekst w polu wyszukiwania. Wyniki pojawiają się, gdy przerwiesz pisanie; Enter lub **Szukaj** uruchamia wyszukiwanie od razu. Zwykły termin, taki jak `linen`, dopasowuje wartości własnych atrybutów wybranego schematu. Nie przeszukuje powiązanych rekordów.

Aby wyszukiwać szerzej, dodaj kwalifikator do terminu:

| Zapytanie                         | Znajduje                                                                                                   |
| --------------------------------- | ---------------------------------------------------------------------------------------------------------- |
| `linen`                           | Rekordy, które mają „linen” w dowolnej ze swoich wartości tekstowych.                                      |
| `sku:ABC*`                        | Rekordy, których `sku` zaczyna się od `ABC`.                                                               |
| `width_mm:40..60`                 | Rekordy, których liczba `width_mm` wynosi od 40 do 60.                                                     |
| `colors:red`                      | Rekordy powiązane przez `colors` z rekordem, który ma „red” w dowolnej wartości.                           |
| `colors.name:red`                 | To samo, ale tylko w `name` powiązanego rekordu.                                                           |
| `family.product_type.name:laptop` | Przechodzi przez dwie relacje, a następnie dopasowuje `name`.                                              |
| `*:red`                           | Rekordy, które mają „red” w swoich wartościach lub w czymkolwiek powiązanym w odległości do trzech kroków. |
| `@id:ID-1,ID-2`                   | Dokładnie wskazane rekordy.                                                                                |
| `colors.@id:ID-1,ID-2`            | Rekordy powiązane przez `colors` z jednym ze wskazanych rekordów.                                          |

Kilka terminów oddzielonych spacjami musi pasować jednocześnie. Pełną gramatykę opisuje [Składnia wyszukiwania](/pl/guides/search-syntax/).

## Filtry

**Dodaj filtr** zawęża wyniki według wartości atrybutu w wybranym [kontekście](#kontekst). Dostępne operatory zależą od typu:

| Typ                                                     | Operatory                                                                       |
| ------------------------------------------------------- | ------------------------------------------------------------------------------- |
| Łańcuch znaków                                          | Równa się, Zawiera, Zaczyna się od                                              |
| Liczba, liczba całkowita, data, data i godzina, godzina | Równa się, Większe niż, Większe lub równe, Mniejsze niż, Mniejsze lub równe     |
| Wartość logiczna                                        | Równa się                                                                       |
| Status                                                  | Równa się, z wyborem spośród etykiet statusu                                    |
| Użytkownik lub zespół                                   | Równa się osobie lub zespołowi albo **Przypisane do mnie (lub moich zespołów)** |
| Plik                                                    | Tylko Obecność wartości                                                         |

Każdy typ ma też operator **Obecność wartości**: wybierz **Ma wartość** lub **Brak wartości**. Dla atrybutu plikowego **Ma wartość** znajduje rekordy z co najmniej jednym załączonym plikiem, a **Brak wartości** rekordy bez żadnego pliku.

Możesz też filtrować według atrybutu powiązanego rekordu, na przykład `brand.name`, przez maksymalnie trzy relacje.

Gdy rekordy innego schematu są [częścią](/pl/reference/blueprint/#rekordy-składowe) przeglądanych, np. pozycje zamówienia są częścią zamówień, lista pól proponuje filtr dla każdego atrybutu `owned_records`, nazwany od niego: **Pozycje – zawiera**. Wybierz rekordy dowolnego schematu, na który wskazują pozycje, np. towary lub magazyny: zamówienie pasuje, gdy jedna z jego pozycji wskazuje zaznaczony rekord. Wyszukiwanie tekstu również znajduje zamówienia przez te rekordy. Aby filtrować według własnych wartości pozycji, np. ilości, wpisz ścieżkę w zapytaniu; zobacz [Rekordy, które wskazują na wybrane](/pl/guides/search-syntax/#rekordy-które-wskazują-na-wybrane).

Ścieżka może też przechodzić przez relację, która wskazuje kilka schematów, na przykład `item`, który jest produktem albo materiałem. Lista pól oferuje taką ścieżkę, gdy tabela schematu ma ją jako kolumnę. Gdy atrybut ma tylko część powiązanych schematów, lista pól podaje które, na przykład **Tylko w: Produkt**, a rekordy powiązane z pozostałymi nie pasują do filtra. Kolumny przez taką relację pokazują dla tych rekordów pustą komórkę, a sortowanie umieszcza je na końcu.

Lista obejmuje też [atrybuty wielokrotnego użytku](/pl/builders/modeling/#wielokrotne-użycie-atrybutów) dołączone do rekordów schematu, jeśli ich definicja ustawia zarówno `searchable`, jak i `facetable`.

Filtr możesz również utworzyć z poziomu tabeli: najedź na komórkę i wybierz jej ikonę filtra, **Filtruj: _pole_ = _wartość_…**. Okno **Dodaj filtr** otworzy się z wypełnionym polem i wartością.

Każdy aktywny filtr jest widoczny jako etykieta pod polem wyszukiwania. Wszystkie filtry, fasety i zapytanie wyszukiwania muszą pasować jednocześnie.

**Znacznik** zawęża wyniki do rekordów z [tagiem systemowym](/pl/builders/modeling/#tagi-systemowe-i-metadane), np. dodanym przez przepływ pracy lub agenta. Lista pokazuje tagi rekordów danego schematu, od najczęściej używanych, wraz z liczbą rekordów z każdym z nich; wpisz początek nazwy, aby znaleźć pozostałe. Każdy wybrany tag dodaje etykietę, a wyniki muszą mieć wszystkie wybrane tagi.

**Stan eksportu** pojawia się, gdy jakieś rozszerzenie eksportuje rekordy. Zawęża wyniki do rekordów z jednym stanem, np. **Odrzucony**, w jednym miejscu docelowym. Wymaga uprawnienia `data_health.read`.

**Jakość danych** zawęża wyniki według nierozwiązanych [ustaleń reguł](/pl/builders/rules/#pracuj-z-ustaleniami): **Otwarte problemy**, **Tylko potwierdzone problemy** lub **Bez problemów**. Każdy rekord pasuje do dokładnie jednej z tych opcji. Wymaga uprawnienia `rules.read`.

## Fasety relacji

Na szerokich ekranach panel **Przeglądaj według** obok wyników wyświetla cele jednego atrybutu relacji wraz z licznikami. Kliknij cel, aby zachować tylko powiązane z nim rekordy. Kliknij go ponownie lub wybierz **Wszystkie**, aby wyczyścić wybór. Wybór pojawia się jako pigułka filtra, tak jak inne filtry.

Gdy schemat docelowy ma hierarchię, na przykład pole `category.parent` z `tree: true`, panel wyświetla drzewo:

- Rozwiń węzeł, aby wczytać jego elementy podrzędne.
- Liczniki przy każdym węźle obejmują wszystko, co znajduje się pod nim. Rekord przypisany do dwóch podkategorii jest liczony raz.
- Wybranie węzła nadrzędnego dopasowuje też rekordy przypisane do jego potomków.
- Liczniki uwzględniają zapytanie wyszukiwania i zakres wersji. Filtry atrybutów i inne fasety na nie nie wpływają.
- Bez zapytania wyszukiwania uwzględnienie ostatnich zmian w licznikach może potrwać około 30 sekund. Nowe kategorie pojawiają się od razu.

Gdy sam schemat jest hierarchią, na przykład kategorie, panel może wyświetlić jego własne drzewo pod nazwą schematu. Wybranie węzła zachowuje wtedy ten rekord i wszystko, co znajduje się pod nim.

Pole **Przeglądaj według** proponuje też ścieżki relacji, po relacjach samego schematu, na przykład **Model → Marka**, aby przeglądać pojazdy według marki ich modelu. Ścieżka przechodzi tylko przez relacje jednowartościowe, maksymalnie przez trzy. Wyświetla drzewo, gdy schemat, na którym się kończy, ma hierarchię, a wybór węzła działa tak samo jak dla relacji bezpośredniej.

W polu **Przeglądaj według** wybierz inny atrybut relacji lub ścieżkę albo ukryj panel. Domyślnie panel otwiera się dla atrybutu wskazanego przez schemat w `views.explorer`, a w przeciwnym razie dla pierwszej relacji powiązanej z hierarchią. Schemat może też domyślnie pozostawiać panel zamknięty. Attricat zapamiętuje Twój wybór dla każdego schematu w tej przeglądarce, a zapisane i udostępnione wyszukiwania go zachowują.

Aby wybrać kilka celów jednego atrybutu, użyj **Dodaj filtr** i wybierz atrybut relacji. Kilka zaznaczeń w jednym atrybucie domyślnie oznacza _dowolny z nich_. Gdy zaznaczysz więcej niż jeden, **Dopasowanie** w oknie wyboru przełącza między **Dowolny z wybranych** a **Wszystkie wybrane**; przy wszystkich rekord musi wskazywać każdy zaznaczony cel, a pigułka brzmi „wszystkie z …”. Przy filtrze takim jak **Pozycje – zawiera** każdy cel może być na innej pozycji: wszystkie z Widget i Gadget znajduje zamówienia z pozycją z widgetem i pozycją z gadgetem. Zaznaczenia w różnych atrybutach muszą pasować jednocześnie.

Gdy relacja wskazuje kilka schematów, na przykład produkty i materiały, **Schemat celu** w oknie wyboru przełącza między ich rekordami. **Przeglądaj** otwiera ten schemat w nowej karcie przeglądarki rekordów, gdzie możesz wyszukiwać, filtrować i zaznaczać rekordy w tabeli; przycisk **Dodaj** z liczbą zaznaczonych rekordów dodaje je do filtra. **Przeglądaj według** również pokazuje taką relację, z rekordami wszystkich jej schematów docelowych razem, ale ścieżka nie może przez nią przejść dalej.

## Kontekst

Selektor **Kontekst** w **Zakresie wyszukiwania** pokazuje wartości rozstrzygnięte w danym kontekście: własną wartość kontekstu, jeśli ją ma, a w przeciwnym razie wartość dziedziczoną. Zobacz [Konteksty](/pl/guides/contexts/).

Kolumny tabeli, etykieta rekordu, filtry i sortowanie korzystają z wybranego kontekstu. Na przykład po wybraniu kontekstu `pl` przetłumaczona nazwa jest wyświetlana, filtrowana i sortowana po polsku, a rekord bez polskiej nazwy pokazuje nazwę dziedziczoną. Wyszukiwanie tekstowe dopasowuje wartości we wszystkich kontekstach.

Jeśli wybrany kontekst jest [kanałem publikacji](/pl/guides/publishing/), tabela zyskuje kolumnę **Publikacja (_kontekst_)**, która pokazuje, czy każdy rekord jest w nim opublikowany. Można ją posortować, aby nieopublikowane rekordy znalazły się na początku.

## Sortowanie i układ kolumn

Kliknij nagłówek kolumny, aby sortować. Kolumnę można sortować, gdy zawiera jedną wartość skalarną na rekord. Kolumny, które podążają za relacją wielowartościową, są wyświetlane, ale nie można ich sortować.

W widoku **Wszystkie wersje** sortowanie według powiązanej wartości działa tylko wtedy, gdy wszystkie pasujące rekordy są w tej samej wersji.

**Kolumny** pozwalają pokazywać, ukrywać i zmieniać kolejność kolumn. Układ jest zapisywany w przeglądarce. Kolumna **Znaczniki systemowe** jest ukryta, dopóki jej nie włączysz; kliknij w niej tag, aby filtrować według niego.

Aby zobaczyć rekordy wymagające uwagi, użyj filtra **Jakość danych** z opcją **Otwarte problemy**. Rekord wymaga uwagi, gdy ma otwarte ustalenie. Ustalenia aktualizują się po zakończeniu sprawdzania rekordu, więc właśnie zapisany rekord może przez chwilę pokazywać poprzedni stan.

Rekordy wymagające uwagi mają też [tag systemowy](/pl/builders/modeling/#tagi-systemowe-i-metadane) `attricat.needs_attention`, widoczny w kolumnie **Znaczniki systemowe**, więc każdy może filtrować według niego przez **Znacznik**, także bez `rules.read`. Strona rekordu pokazuje jego ustalenia.

## Tablica

Gdy schemat ma status lub inne pole o stałych wartościach, przyciski **Tabela** i **Tablica** nad wynikami przełączają między tabelą a tablicą. Tablica ma kolumnę dla każdej wartości pola, a w niej rekordy znalezione przez bieżące wyszukiwanie, które tę wartość mają, wraz z ich liczbą; rekordy bez wartości trafiają do kolumny **Nie ustawiono**, jeśli takie są. Gdy takich pól jest kilka, **Grupuj według** wybiera jedno.

Kolumna pokazuje pierwsze 20 rekordów; zawęź wyszukiwanie, aby zobaczyć pozostałe. Kliknij kartę, aby otworzyć rekord. Wybrany układ jest zapamiętywany w przeglądarce osobno dla każdego schematu i nie jest częścią zapisanego ani udostępnionego wyszukiwania.

Jeśli możesz zmieniać rekordy, przeciągnij kartę za uchwyt do innej kolumny, aby zapisać w rekordzie wartość tej kolumny. Z klawiatury naciśnij spację na uchwycie, wybierz kolumnę strzałkami w lewo i w prawo i naciśnij spację ponownie. Status zmienia się tylko zgodnie ze swoimi przejściami: podczas przeciągania kolumny, do których karta nie może trafić, są przygaszone, a gdy serwer odmówi zmiany, na przykład wymagającej roli, której nie masz, karta wraca na miejsce z wyjaśnieniem. Aby wyczyścić wartość, zmień pole w rekordzie.

## Zapisywanie i udostępnianie wyszukiwań

Przeglądarka przechowuje wszystko, co w niej ustawisz, w adresie URL strony, więc przeładowanie strony lub wysłanie linku odtwarza ten stan.

- **Zapisz wyszukiwanie** zapisuje wyszukiwanie pod nazwą. Wybierz **Prywatne**, aby zachować je dla siebie, albo **Obszar roboczy**, aby udostępnić je każdemu członkowi, który może odczytywać rekordy. Zapisane wyszukiwania otwierasz z listy **Zapisane wyszukiwania**. Nazwa musi się różnić od nazw wszystkich zapisanych wyszukiwań, które już widzisz.
- Zmiana zapisanego wyszukiwania oznacza je jako mające niezapisane zmiany. **Zapisz zmiany** je aktualizuje, a **Zapisz wyszukiwanie** zapisuje kopię.
- [Pakiet rozwiązania](/pl/builders/solution-packs/#reguły-przepływy-pracy-i-zapisane-wyszukiwania) może dodać gotowe wyszukiwania z widocznością **Obszar roboczy**, na przykład kolejki do przeglądu. Pojawiają się na tej samej liście, a ich właścicielem jest osoba, która zastosowała pakiet.
- Zapisane wyszukiwania schematu widać też jako linki nad jego wynikami, obok **Wszystkie** dla zwykłej listy, więc każde jest o jedno kliknięcie. Pokazuje się tam dziesięć najnowszych; przycisk **Zapisane wyszukiwania** wyświetla wszystkie.
- **Udostępnij wyszukiwanie** kopiuje link. Długie wyszukiwania są zapisywane jako migawka i udostępniane jako krótki link.

Link nigdy nie nadaje dostępu. Osoba, która go otwiera, musi być członkiem obszaru roboczego z uprawnieniem do odczytu rekordów i widzi tylko to, na co pozwala jej rola.

## Działania na wielu rekordach

Zaznacz pole wyboru na początku wiersza, aby wybrać jego rekord; pole w nagłówku tabeli zaznacza wczytane wiersze. Możesz zaznaczyć do 50 rekordów. Zaznaczenie zostaje po zmianie zapytania, sortowania lub filtrów, więc możesz zebrać rekordy z kilku wyszukiwań tego samego schematu. Kliknij **Wybrano N rekordów**, aby przejrzeć listę i usunąć z niej rekordy.

Menu **Akcje** działa na zaznaczeniu:

- **Wyślij do rozmowy z agentem** wysyła rekordy do [rozmowy z agentem](/pl/guides/agents/) wraz z instrukcjami.
- **Utwórz zapisane wyszukiwanie** zapisuje wyszukiwanie obejmujące dokładnie te rekordy.
- **Eksportuj do CSV** zapisuje zaznaczone rekordy w pliku, który czyta [import](/pl/guides/csv-import-export/).
- **Usuń N rekordów** usuwa je po potwierdzeniu, jeśli masz uprawnienie do usuwania rekordów. Usuwane są wszystkie albo żaden: gdy któregoś nie można usunąć, okno podaje powód.
- Zainstalowane rozszerzenia mogą dodać własne działania zbiorcze.

**Wybór zaawansowany…** w polu relacji otwiera Przeglądarkę w nowej karcie, aby wybrać cele; zobacz [Relacje](/pl/guides/records/#relacje). Ta karta zaczyna w trybie zaznaczania dla schematu docelowego, a pasek nad tabelą przekazuje zaznaczone rekordy przyciskiem **Dodaj zaznaczone rekordy**, a **Utwórz** dodaje do zaznaczenia nowy rekord. Zapisywanie zaznaczenia jako wyszukiwania, wysyłanie go do agenta i inne akcje na zaznaczeniu nie są tam dostępne, a karta, także otwarty z niej formularz rekordu, nie pokazuje bocznej nawigacji aplikacji.

## Akcje i wykonania rozszerzeń

Rozszerzenie może udostępnić akcję, na przykład generowanie dokumentów, w podglądzie rekordu, w menu wiersza, w menu **Akcje** lub dla bieżącego zaznaczenia. Takie akcje zawsze używają zapisanych danych. Jeśli w tej samej karcie przeglądarki masz niezapisane zmiany zaznaczonego rekordu, okno akcji o tym informuje i prowadzi do edytora, abyś mógł je najpierw zapisać.

Wykonanie akcji tworzy zadanie działające w tle. Możesz zamknąć okno lub opuścić stronę; wykonanie trwa dalej, a po jego zakończeniu zobaczysz powiadomienie. Otwórz **Profil → Wykonania rozszerzeń**, aby śledzić swoje wykonania, anulować trwające i pobrać ich wyniki. Status pokazuje, czy wykonanie się zakończyło; rozszerzenie osobno podaje, ile rekordów przetworzono pomyślnie, ile się nie udało, a ile pominięto.

Twoje wykonania widzisz tylko Ty oraz członkowie zarządzający rozszerzeniami. Wyniki możesz pobrać tylko wtedy, gdy nadal masz dostęp do odczytu każdego rekordu z wykonania. Wyniki są dostępne po zakończeniu wykonania i przechowywane przez 30 dni.

## Dodawanie pola

Jeśli możesz zmieniać schemat, **Akcje → Dodaj pole** dodaje pole bez opuszczania listy. Podaj etykietę i wybierz, co pole przechowuje; Attricat zapisze następną wersję schematu, opublikuje ją i przeniesie do niej istniejące rekordy, a pole pojawi się na stronie rekordu oraz, gdy tabela ma skonfigurowane kolumny, jako kolumna. Dane rekordów się nie zmieniają.

Pole dodane w ten sposób jest opcjonalne. Aby je uczynić wymaganym, ustawić wartość domyślną lub zmienić cokolwiek innego, otwórz schemat z tego samego menu. Schemat z nieopublikowanym szkicem jest tam kierowany najpierw, aby szkic został świadomie opublikowany lub odrzucony. Zobacz [Wersje i migracja](/pl/builders/revisions/).

## Otwieranie rekordu

Kliknij wynik, aby otworzyć jego podgląd. W panelu obok wyników klawisze **J** i **K** albo strzałki w jego nagłówku otwierają następny i poprzedni wynik. Stamtąd możesz edytować rekord, zobaczyć jego historię lub otworzyć powiązane rekordy; **Szczegóły** obok relacji jednokrotnego wyboru pokazują wartości powiązanego rekordu także w podglądzie. Zobacz [Praca z rekordami](/pl/guides/records/).
