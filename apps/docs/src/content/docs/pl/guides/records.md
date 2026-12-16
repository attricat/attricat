---
title: Praca z rekordami
description: Twórz, edytuj i usuwaj rekordy, pracuj z wartościami kontekstowymi, plikami i relacjami oraz korzystaj z historii zmian.
---

Rekord to jeden element katalogu, na przykład produkt lub kategoria. Jego schemat określa, jakie ma atrybuty, jak są one walidowane i jak wygląda układ jego strony.

Strona rekordu ma jeden rząd kart pod paskiem narzędzi. Karta **Dane**, wybrana na początku, zawiera pola rekordu oraz, gdy obszar roboczy ma więcej niż jeden kontekst, kartę dla każdego z nich. Pozostałe karty to **Jakość danych**, **Komentarze**, **Agenci**, **Kontrola rekordu**, **Znaczniki i metadane** oraz **Eksporty**; niektóre pojawiają się tylko wtedy, gdy mają zastosowanie. Rozszerzenia mogą dodawać własne karty; te, które się nie mieszczą, są w menu **Więcej**.

## Tworzenie rekordu

W Przeglądarce wybierz **Utwórz rekord** (lub **Utwórz: *Schemat***, gdy wybrany jest schemat). Jeśli najpierw trzeba wybrać schemat, wpisz fragment jego nazwy lub kodu, aby zawęzić listę. Wypełnij formularz i zapisz. Nowe rekordy zawsze korzystają z bieżącej opublikowanej wersji schematu.

Jeśli schemat pokazuje powiązane rekordy w edytowalnej tabeli, na przykład [składowe](/pl/reference/blueprint/#rekordy-składowe) pozycje zlecenia, tę tabelę możesz wypełnić już w formularzu tworzenia; wiersze zostaną utworzone razem z rekordem w tym samym zapisie. Zobacz [Pozycje zlecenia](/pl/reference/blueprint/#pozycje-zlecenia).

Formularz tworzenia przechowuje niezapisane wartości, także te wiersze, na czas trwania karty przeglądarki. Jeśli przeładujesz stronę lub do niej wrócisz, Attricat zaproponuje **Przywróć szkic** lub **Odrzuć szkic**. Szkic jest usuwany po zapisaniu. Szkice nigdy nie zawierają haseł ani plików.

Wartości wpisane podczas tworzenia rekordu są zapisywane w kontekście domyślnym. Atrybuty z `default_value` są od początku wypełnione. Pól, których nie można wypełnić, nie ma w formularzu tworzenia, dopóki nie mają wartości: [generowanego](/pl/reference/blueprint/#wartości-generowane) numeru, nadawanego przy zapisie, salda, wartości ustawianej przez przesunięcie i innych pól tylko do odczytu. Pojawiają się na stronie rekordu po jego zapisaniu. Schemat bez żadnego pola do wypełnienia, np. stan magazynowy tworzony przez przyjęcia towaru, w ogóle nie oferuje tworzenia: ani w Przeglądarce, ani na liście **Utwórz rekord**, ani w polach relacji i akcjach **Utwórz: …**. Tak samo [rekordy będące częścią innego](/pl/reference/blueprint/#rekordy-składowe), np. pozycje zamówienia: dodaj je w tabeli pozycji zamówienia.

**Duplikuj rekord**, w menu **Akcje** rekordu lub w menu wiersza w Przeglądarce, jest dostępne, gdy schemat rekordu [pozwala na duplikaty](/pl/reference/blueprint/#duplikaty). Prosi o potwierdzenie, a następnie tworzy kopię z wartościami, relacjami i plikami rekordu i otwiera kopię. Ta opcja jest dostępna tylko wtedy, gdy Twoja rola przyznaje `records.write` w całym obszarze roboczym, ponieważ tworzy ona nowy rekord; przyznanie ograniczone do niektórych rekordów nie wystarczy.

Wartości [kluczy unikalnych](/pl/reference/blueprint/#klucze-unikalne) schematu nie są kopiowane, ponieważ kopia nie może ich współdzielić z oryginałem: dla klucza unikalnego w całym obszarze roboczym pomijana jest wartość z kontekstu domyślnego, a dla klucza unikalnego w kontekście – wartości ze wszystkich kontekstów. Uzupełnij je w kopii. Jeśli atrybut klucza jest wymagany, okno dialogowe prosi o jego nową wartość przed skopiowaniem i sprawdza ją tak jak przy nowym rekordzie. Jeśli nie może o nią poprosić, np. dla atrybutu tylko do odczytu albo rekordu składowego kopiowanego rekordu, kopii nie można utworzyć: okno dialogowe informuje o tym i proponuje zamiast tego **Utwórz kolejny rekord: *Schemat***.

Schemat może określić wartości, z którymi startuje kopia, np. status ustawiony z powrotem na roboczy. [Rekordy składowe](/pl/reference/blueprint/#rekordy-składowe), np. pozycje zamówienia, są zawsze kopiowane razem z rekordem: okno dialogowe podaje, ile z nich zostanie skopiowanych, a kopia dostaje własne kopie tych rekordów. Duplikat zostaje odrzucony i nic nie jest kopiowane, jeśli któraś kopia zaksięgowałaby przesunięcie albo nie masz dostępu do niektórych z nich.

## Edycja wartości

Rekord edytujesz bezpośrednio na jego stronie; nie ma osobnego formularza edycji. Każde pole, które możesz zmienić, jest edytowalną kontrolką w układzie schematu i pokazuje wartości dla jednego kontekstu naraz. Przełączaj je kartami kontekstów; konteksty, które się nie mieszczą, są na liście **Więcej kontekstów**. Jeśli nie możesz edytować rekordu, widzisz tylko jego wartości.

Każde pole zapisuje się osobno:

- Pola tekstowe, liczbowe i daty zapisują się, gdy opuścisz pole. Pola jednowierszowe zapisują się też po naciśnięciu Enter.
- Listy wyboru, pola wyboru, statusy, pola użytkowników i zespołów, relacje i pliki zapisują się od razu po zmianie.
- Escape przywraca zapisaną wartość.
- Pola Markdown pokazują sformatowany tekst, a adresy stron, e-mail i numery telefonów są linkami, które je otwierają. Aby zmienić takie pole, kliknij je poza linkami albo wybierz jego ikonę ołówka; po opuszczeniu pola znów widać jego wartość.

Każde zapisane pole to osobna zmiana z własnym wpisem w historii i dzienniku audytu. Jeśli rekord jest opublikowany, pierwsze zapisane pole cofa jego publikacje, chyba że Twoja rola je zachowuje; zobacz [Publikowanie](/pl/guides/publishing/#co-cofa-publikację).

Pola wyświetlane w nagłówku strony są dostępne do edycji na samej górze. Edytowalne pola, których układ nie pokazuje, znajdują się w sekcji **Pozostałe atrybuty** i pozostają tam jako wartości, gdy są zablokowane.

Każde pole informuje, skąd pochodzi jego wartość:

- Wartość wpisana bezpośrednio w tym kontekście jest jego własną wartością.
- **Dziedziczone z kontekstu *X*** oznacza, że ten kontekst nie ma wartości i pokazuje wartość przodka. Wpisanie wartości tworzy nadpisanie tylko dla tego kontekstu. Wyczyszczenie nadpisania przywraca wartość dziedziczoną.
- **Zarządzane w kontekście domyślnym** oznacza, że atrybut można edytować tylko w kontekście domyślnym.
- **Zarządzane przez działania systemowe** oznacza, że atrybut jest `readonly`: utrzymuje go integracja, przepływ pracy lub agent.
- **Zmienia się tylko przez dokumenty, takie jak przyjęcia i wydania** oznacza, że atrybut jest saldem, np. stanem magazynowym. Zobacz [Stany magazynowe i inne salda](#stany-magazynowe-i-inne-salda).

Kłódka obok etykiety pola oznacza, że nie możesz go tu zmienić. Wskaż kłódkę albo przejdź do niej klawiszem Tab, aby zobaczyć powód: przesunięcie rekordu zostało zaksięgowane, inne rekordy wskazują na ten rekord albo status rekordu blokuje pole (zobacz [Rekordy kontrolowane](#rekordy-kontrolowane)).

Etykieta każdego pola zaczyna się ikoną jego typu. Wybierz ją, aby zobaczyć szczegóły pola: kod, który prowadzi do deklarującego go schematu, typ wartości, źródło wartości, powiązania z innymi polami określone w schemacie i wyniki kontroli jakości danych. Pole z wynikami kontroli albo takie, którego edytor z rozszerzenia się nie wczytał, pokazuje zamiast niej ikonę ostrzeżenia.

Pola pokazują obramowanie, gdy wskażesz je kursorem lub przejdziesz do nich klawiszem Tab, a wskazówki pola widać podczas jego edycji.

Każdy zapis waliduje cały rekord w każdym kontekście. Jeśli zmiana unieważniłaby którykolwiek kontekst, nie zostaje zapisana: pozostaje w polu wraz z błędem, a strona pokazuje, ile zmian nie jest jeszcze zapisanych. Odrzucone zmiany są wysyłane ponownie z następnym zapisywanym polem, więc kilka brakujących wymaganych wartości możesz uzupełniać po kolei. Escape w polu porzuca jego odrzuconą zmianę. Zobacz [Walidacja](/pl/builders/validation/).

Jeśli wybierzesz inny kontekst, gdy zmiany wciąż się zapisują, Attricat otworzy go po ich zapisaniu. Jeśli zmiana została odrzucona, najpierw zapyta: **Odrzuć i wyjdź** porzuca zmianę i otwiera kontekst.

Schemat może też zawierać kontrole, na przykład „data ważności nie może być wcześniejsza niż data rozpoczęcia” albo „każdy zakład należy do tego dostawcy”, a obszar roboczy może egzekwować reguły jakości danych. Gdy któraś z nich nie przejdzie, komunikat podaje nazwę kontroli lub reguły i opisuje problem. Zmień wskazane pola w wymienionych kontekstach. Jeśli komunikat dotyczy powiązanego rekordu, na przykład niezatwierdzonego zakładu, najpierw popraw lub zastąp ten rekord.

Jeśli ktoś inny zmieni rekord, gdy masz niezapisane zmiany, ostrzeżenie zaproponuje **Zachowaj moje zmiany** lub **Użyj najnowszych wartości**.

## Zmiana statusu

Pole statusu, na przykład *Szkic*, *W przeglądzie* lub *Wydany*, to lista wyboru. Schemat może ograniczać, które statusy mogą nastąpić po bieżącym, i określać warunki zmiany. Statusu może nie dać się wybrać lub zapisać z jednego z tych powodów:

- **Opcja jest wyłączona.** Schemat nie pozwala na tę zmianę z bieżącego statusu. Na przykład wydany dokument może najpierw wymagać powrotu do *Szkicu*, zanim znów trafi do przeglądu. Przechodź przez dozwolone statusy.
- **Opcja jest wyłączona i pokazuje *Zablokowane*** wraz z niespełnionymi warunkami. Zmiana jest dozwolona, ale zapisany rekord nie spełnia jeszcze jej warunków. Uzupełnij to, czego wymagają, a potem wybierz status.
- **Zmiana zostaje odrzucona** z komunikatem takim jak *status transition conditions are not met: Set an approver before release (approver-set)*. Zmiana jest dozwolona, ale zapisywane wartości nie spełniają jej warunków. Podobny komunikat zaczynający się od *enforcing rules are violated* oznacza, że zmianę chroni reguła jakości danych. Nic nie zostaje zapisane.

Aby to naprawić, przeczytaj wymienione warunki i uzupełnij to, czego wymagają. Odrzucony status pozostaje w polu i jest wysyłany ponownie z następnym zapisywanym polem, więc możesz wybrać *Wydany*, a potem uzupełnić osobę zatwierdzającą. Niektóre warunki zależą od innych rekordów, np. „każde działanie korygujące jest zamknięte”; najpierw zaktualizuj te rekordy, a potem ponownie zmień status.

Warunki są sprawdzane w każdym kontekście, w którym zmienia się status. Jeśli status jest dziedziczony, zmiana w kontekście domyślnym musi spełniać warunki również w każdym kontekście potomnym.

Integracje mogą sprawdzić, które statusy są dostępne, bez próby zapisu; zobacz [Warunki przejść](/pl/builders/validation/#warunki-przejść).

## Relacje

Pole relacji jest polem wyszukiwania: wpisz fragment etykiety celu i wybierz go z listy. Pole, które wskazuje kilka rekordów, pokazuje każdy z nich jako etykietę; ✕ na etykiecie albo Backspace w pustym polu ją usuwa. Na stronie rekordu każda zmiana zapisuje się od razu. Relacja, która może wskazywać kilka schematów, przeszukuje wszystkie i grupuje wyniki według schematu, a **Utwórz „…”** i **Wybór zaawansowany…** pytają, którego schematu dotyczą. Gdy schematów jest więcej, pole najpierw pokazuje ich listę: wybierz jeden, aby przeszukać jego rekordy. Zamknięcie listy bez wyboru, wyczyszczenie pola albo Backspace w pustym polu wraca do listy schematów.

Relacja jednokrotnego wyboru, która wskazuje rekord, ma obok niego przycisk **Szczegóły**: pokazuje on wartości powiązanego rekordu w tym samym kontekście pod polem, a **Ukryj szczegóły** je zamyka.

Aby znaleźć cele za pomocą filtrów, sortowania lub przeglądania, wybierz **Wybór zaawansowany…** na początku listy. [Przeglądarka](/pl/guides/explore/) otwiera się w nowej karcie ze schematem docelowym, a jej tabela jest w trybie zaznaczania; relacja ograniczona do celów innego pola, np. przeliczników wybranego produktu, otwiera się z tym filtrem. Zaznacz w tabeli do 50 rekordów, a w relacji jednokrotnego wyboru jeden, i kliknij **Dodaj zaznaczone rekordy** na pasku nad tabelą. Karta się zamyka, a pole dodaje te rekordy; relacja jednokrotnego wyboru przyjmuje wybrany rekord. Komunikat informuje, który rekord wybrano albo ile rekordów dodano. Jeśli najpierw zamkniesz formularz rekordu, karta Przeglądarki nie może już przekazać wyboru. Jeśli przeglądarka zablokuje nową kartę, zezwól tej witrynie na wyskakujące okna.

Jeśli potrzebnego rekordu jeszcze nie ma, utwórz go bez opuszczania formularza: kliknij **Utwórz „…”** na końcu listy. Nad formularzem otwiera się panel z [polami szybkiego tworzenia](/pl/builders/views/#szybkie-tworzenie) schematu docelowego i jego polami wymaganymi. Wpisany tekst trafia do pola etykiety, a wartości wymagane przez relację, np. wybrany produkt, są już uzupełnione. **Pokaż pełny formularz** pokazuje wszystkie pola i zachowuje wpisane wartości; **Pokaż mniej pól** wraca do krótkiej wersji. Po zapisaniu pole przyjmuje nowy rekord. Jeśli jedna z wartości musi być unikalna, a ma ją już inny rekord, panel o tym informuje i proponuje **Użyj istniejącego rekordu**, co wybiera tamten rekord. Pola relacji w panelu mogą w ten sam sposób tworzyć własne rekordy, w kolejnym panelu nad nim. Tworzenie w miejscu wymaga uprawnienia `records.write` dla całego obszaru roboczego.

Rekordy można też tworzyć w karcie Przeglądarki: kliknij **Utwórz** u jej góry. Formularz nowego rekordu zaczyna od wartości filtrów relacji z tej karty, np. wybranego produktu, więc rekord pasuje do relacji. Po zapisaniu karta wraca do Przeglądarki z nowym rekordem zaznaczonym obok rekordów zaznaczonych wcześniej; **Utwórz i dodaj kolejny** zaznacza każdy utworzony rekord. Następnie jak zwykle kliknij **Dodaj zaznaczone rekordy**. **Anuluj** w formularzu wraca do Przeglądarki bez utraty zaznaczenia.

Strona rekordu proponuje **Utwórz: *Schemat*** dla rekordów, które do niego linkują, np. nowe zamówienie od klienta, gdy jego schemat deklaruje [akcje tworzenia powiązanych rekordów](/pl/builders/views/#tworzenie-powiązanych-rekordów), oraz obok każdej listy rekordów linkujących. Formularz tworzenia otwiera się z relacją już ustawioną na ten rekord. Takiej akcji nie ma, gdy relacji nie można ustawić w nowym rekordzie, np. pozycji magazynowej, którą ustawia przesunięcie przyjęcia towaru.

Wartości relacji są kontekstowe jak każda inna wartość: produkt może mieć inny zestaw kategorii na jednym rynku.

## Pliki

Wybierz lub upuść pliki; każdy z nich jest sprawdzany pod kątem reguł atrybutu dotyczących typu, rozszerzenia i rozmiaru. Szczegóły pola, otwierane ikoną przed jego etykietą, podają przyjmowane typy i rozmiar oraz liczbę plików. W zapisanym rekordzie pliki są przesyłane i zapisywane od razu. W formularzu tworzenia są przesyłane podczas tworzenia rekordu; jeśli przesłanie się nie powiedzie, rekord nie powstaje, a plik możesz przesłać ponownie lub usunąć.

Nowy plik przechodzi przez następujące stany: **Przesyłanie**, **W kolejce**, **Przetwarzanie** i **Gotowy**. Obrazy otrzymują miniaturę i wersję w rozmiarze do wyświetlania. Plik można pobrać, gdy jest gotowy. Jeśli przetwarzanie się nie powiedzie, plik pokazuje stan **Niepowodzenie**; administrator może ponowić próbę.

Pola plików przyjmujące tylko obrazy wyświetlają galerię. Wybierz obraz, aby otworzyć większy podgląd z powiększaniem i przechodzeniem do poprzedniego lub następnego obrazu. Jeśli możesz edytować rekord, możesz dodawać obrazy, usuwać je przyciskiem w ich rogu lub z menu **Akcje** w podglądzie oraz przesuwać je wcześniej lub później, jeśli kolejność plików atrybutu ma znaczenie. Usunięcie obrazu odłącza go od rekordu. Uwagi rozszerzenia o obrazie są pod przyciskiem **⋯** obok niego.

## Rekordy kontrolowane

Niektóre schematy używają statusów do kontrolowania cyklu życia rekordu. Wtedy:

- Lista wyboru statusu wyłącza przejścia, których nie możesz wykonać, i wyjaśnia dlaczego: przejście wymaga uprawnienia lub roli, której nie masz, albo musi je wykonać ktoś inny (np. osoba, która przesłała dokument do przeglądu, nie może go zatwierdzić).
- W statusie ostatecznym, takim jak *Wydany*, część pól lub wszystkie są tylko do odczytu, nie można dodawać ani usuwać plików, a rekordu nie można usunąć. Kłódka obok każdego pola tylko do odczytu wskazuje status, który je blokuje, i statusy, na które możesz go zmienić. Aby poprawić rekord, zmień jego status przejściem korygującym przewidzianym w schemacie, a potem edytuj. Właściciele i administratorzy widzą też nad polami wiersz z przyciskiem **Odblokuj…**, który zmienia status na dowolną opcję, nawet bez przejścia korygującego. Korekty i odblokowania są zapisywane w dzienniku audytu.
- Gdy rekord zostaje zatwierdzony, zatwierdzenie jest powiązane z dokładnie tą treścią, którą przejrzano. Edycja tej treści unieważnia zatwierdzenie, a rekord w tym samym zapisie wraca do wcześniejszego statusu.
- Pliki sfinalizowanych rekordów mogą być objęte blokadą retencji do określonej daty.

Karta **Kontrola rekordu** wyświetla, od najnowszych, zatwierdzenia wraz z informacją, kto i kiedy zatwierdził oraz czy zatwierdzenie jest nadal ważne, a także blokady retencji plików rekordu.

## Stany magazynowe i inne salda

Niektóre schematy prowadzą sumę bieżącą, którą zmieniają inne rekordy, np. stan magazynowy, który przyjęcia towaru zwiększają, a wydania zmniejszają. O tym, które rekordy to robią, decyduje [schemat](/pl/reference/blueprint/#salda-i-przesunięcia).

- Suma jest pokazywana jako wartość, nigdy jako pole do edycji: zmieniają ją tylko przyjęcia, wydania i inne rekordy przesunięć.
- Zapisanie przyjęcia lub wydania od razu zmienia sumę. Wydanie, które obniżyłoby ją poniżej minimum, zwykle zera, nie zostaje zapisane, a komunikat podaje, ile jest dostępne.
- W przyjęciu lub wydaniu relacja taka jak **Przelicznik jednostek** może pokazywać tylko cele pasujące do innego pola, np. przeliczniki wybranego produktu. Dopóki to pole nie ma wartości, pokazywane są wszystkie cele.
- Zapisane przyjęcie lub wydanie jest zaksięgowane: jego ilość i powiązania są pokazywane jako wartości, każda z kłódką obok etykiety. Pozostałe pola można dalej edytować.
- Aby poprawić zapisane przyjęcie lub wydanie, wybierz **Wycofaj rekord** w menu **Akcje**. Nowy rekord przesuwa tę samą ilość z powrotem i zostaje otwarty. Rekord można wycofać raz, wycofania nie można wycofać, a przyjęcie można wycofać tylko wtedy, gdy jego towar nadal jest na stanie. Następnie zapisz poprawny dokument.
- Przyjęć i wydań nie można usuwać, podobnie jak pozycji magazynowej, która nadal ma stan. **Duplikuj rekord** na przyjęciu lub wydaniu tworzy nowe przesunięcie, które ponownie zmienia sumę.

## Komentarze

Strona rekordu ma kartę **Komentarze**. Komentarze są wyświetlane od najstarszego, a formularz nowego komentarza znajduje się pod nimi; starsze wczytuje **Pokaż wcześniejsze komentarze**. Każdy, kto może odczytać rekord, może dodać komentarz w Markdownie; **Podgląd Markdown** pokazuje, jak będzie wyglądał. Aby wspomnieć o osobie, wpisz `@` i część jej imienia, nazwiska lub adresu e-mail, a następnie wybierz ją z listy strzałkami i klawiszem **Enter** lub **Tab** albo myszą. Wzmianka prowadzi do profilu tej osoby i powiadamia ją w jej [skrzynce](/pl/guides/inbox/), o ile może ona otworzyć rekord. Edycja komentarza powiadamia tylko osoby, o których wspomniano w niej po raz pierwszy. Możesz edytować i usuwać tylko własne komentarze. Jeśli komentarz zmieni się, zanim zapiszesz edycję, zostanie ona odrzucona; odśwież komentarze i przywróć szkic, aby uzgodnić tekst.

## Dodatkowe atrybuty

Niektóre rekordy potrzebują pola, którego nie ma ich schemat. Jeśli obszar roboczy ma opublikowane [atrybuty wielokrotnego użytku](/pl/builders/modeling/#wielokrotne-użycie-atrybutów), wybierz **Dodaj niestandardowy atrybut lub grupę atrybutów** pod polami, aby dołączyć atrybut lub całą grupę tylko do tego rekordu. Dołączone atrybuty pojawiają się w sekcji **Dodatkowe atrybuty**.

## Inteligentne wypełnianie

Gdy agenci są włączeni i możesz edytować rekord, otwórz **Zapytaj o ten rekord** na pasku narzędzi rekordu i wklej tekst, na przykład opis produktu od dostawcy, albo dołącz plik, na przykład kartę katalogową w PDF, dokument Word lub arkusz Excel. Agent zaproponuje wartości dla bieżącego kontekstu. Nic nie zostaje zapisane, dopóki nie wybierzesz **Zastosuj wartości**, co zapisuje wszystkie proponowane wartości jako jedną zmianę. Gdy włączone jest [automatyczne zatwierdzanie](/pl/guides/agents/#automatyczne-zatwierdzanie-zmian-rekordu), agent sam zapisuje zmiany pól.

## Historia

**Zmiany**, w menu **Akcje** rekordu, zawierają listę wszystkich zmian rekordu: co się zmieniło, w którym kontekście, kiedy i kto to zrobił. Zmiany wprowadzone przez agenta pokazują agenta i osobę, która je zatwierdziła. Zmiana, która powiązuje lub odłącza rekord, podaje jego nazwę; kliknij ją, aby otworzyć ten rekord w nowej karcie.

Poprzednie wartości atrybutów są domyślnie przechowywane przez 90 dni. Strona **Zmiany** tylko je wyświetla. Aby przywrócić wcześniejszą wartość, użyj [CLI](/pl/reference/cli/), [API](/pl/reference/api/) lub [agenta](/pl/guides/agents/); przywrócenie jest zapisywane jako nowa zmiana.

## Ustalenia dotyczące jakości danych

Jeśli [reguły jakości danych](/pl/builders/rules/) oznaczą rekord, jego strona pokazuje liczbę otwartych ustaleń. Kliknięcie jej otwiera kartę **Jakość danych**, która je wymienia. Najpoważniejsze ustalenia są na górze. Każde pokazuje nazwę reguły, co jest nie tak i w którym polu, konteksty, w których występuje, oraz kiedy wykryto je po raz pierwszy. Z uprawnieniem `rules.manage` przycisk **Sprawdź ponownie** ponownie sprawdza rekord.

## Aktualizacja do nowszej wersji

Gdy schemat ma nowszą opublikowaną wersję, ikona ostrzeżenia obok odnośnika do schematu u góry strony rekordu informuje, że **Schemat jest nieaktualny**, a jeśli możesz edytować rekord, menu **Akcje** oferuje **Zaktualizuj schemat**. Strona aktualizacji porównuje wartości rekordu z nową wersją i pokazuje pola wymagające odpowiedzi w sekcji **Do sprawdzenia**. Wybierz **Zaktualizuj rekord**, gdy wszystko będzie uzupełnione:

- **Brakujące lub niepasujące wartości.** Wypełnij pole. Opróżnienie pola czyści jego wartość w kontekście domyślnym. Zapisaną wartość, której nowa wersja nie przyjmie, **Odrzuć poprzednią wartość** archiwizuje zamiast tego we wszystkich kontekstach.
- **Nowo wymagany plik.** Wybierz lub upuść plik w jego polu. Zostanie przesłany podczas aktualizacji; jeśli przesłanie się nie powiedzie, rekord nie zostanie zaktualizowany, a plik możesz przesłać ponownie lub usunąć.
- **Wartości w innych kontekstach.** Pola formularza edytują kontekst domyślny. Zapisana wartość w innym kontekście, której nowa wersja nie przyjmie, jest wymieniona w sekcji **Wartości w innych kontekstach**. Podaj zamiennik albo wybierz **Usuń tę wartość z kontekstu *X***. Relacje, pliki i wartości, których nie można już edytować w tym kontekście, można tylko usunąć.
- **Usunięte atrybuty.** W sekcji **Usunięte w wersji *N*** potwierdź **Odrzuć zapisaną wartość atrybutu *X***. Wartość zostanie zarchiwizowana.

Zobacz [Wersje i migracja](/pl/builders/revisions/).

## Publikowanie

Jeśli obszar roboczy korzysta z kanałów publikacji, pasek narzędzi rekordu pokazuje stan publikacji w wybranym kontekście, a menu **Akcje** publikuje rekord lub cofa jego publikację. Zobacz [Publikowanie](/pl/guides/publishing/).

## Eksporty

Jeśli rozszerzenie eksportuje rekordy do marketplace'u lub sklepu internetowego, karta **Eksporty** rekordu pokazuje dla każdego miejsca docelowego stan eksportu, identyfikator rekordu w miejscu docelowym, komunikat błędu z miejsca docelowego i czas ostatniej synchronizacji. Gdy eksport został odrzucony, jest niepewny lub jest ponawiany, w nagłówku rekordu pojawia się ostrzeżenie, które otwiera tę kartę.

| Stan | Znaczenie |
| --- | --- |
| Oczekuje | Rekord czeka na eksport. |
| Zsynchronizowany | Miejsce docelowe ma bieżącą treść rekordu. |
| Odrzucony | Miejsce docelowe odrzuciło rekord. Przyczynę podaje błąd. Gdy poprawisz rekord, następny eksport spróbuje ponownie. |
| Ponawianie | Wystąpił przejściowy błąd; rozszerzenie spróbuje jeszcze raz. |
| Niepewny | Nie wiadomo, czy miejsce docelowe otrzymało ostatnie wysłanie. Rozszerzenie sprawdzi to przed ponownym wysłaniem. |
| Wycofany | Rekord został usunięty z miejsca docelowego po cofnięciu publikacji lub usunięciu. |

**Podgląd** pokazuje ładunek, który rozszerzenie wysłałoby dla rekordu, i to, co odrzuciłoby miejsce docelowe, niczego nie wysyłając; wymaga `records.read` i `records.write` w całym obszarze roboczym. **Ponów** prosi rozszerzenie o ponowny eksport rekordu; wymaga `extensions.manage` oraz `records.read` w całym obszarze roboczym.

## Znaczniki i metadane

Przepływy pracy, agenci, rozszerzenia i klienci API mogą oznaczać rekord [tagami systemowymi i metadanymi](/pl/builders/modeling/#tagi-systemowe-i-metadane). Strona rekordu pokazuje jego tagi systemowe pod tytułem, a karta **Znaczniki i metadane** wyświetla tagi i metadane. Tutaj można je tylko odczytać. Aby znaleźć rekordy z danym tagiem, użyj filtra **Znacznik** w [Przeglądarce](/pl/guides/explore/#filtry).

## Pytanie do agenta

**Zapytaj o ten rekord** otwiera panel, w którym możesz rozpocząć nową [rozmowę z agentem](/pl/guides/agents/) o rekordzie, który właśnie przeglądasz. Wpisz pytanie; rozmowa powstaje w chwili wysłania.

Rekord może mieć dowolnie wiele rozmów. Karta **Agenci** wyświetla je od najnowszej wszystkim, którzy mają `agents.run` i mogą odczytać rekord. Wybierz rozmowę, aby kontynuować ją w panelu, albo otwórz ją na stronie **Agenci**. Rozmowy o rekordach nie pojawiają się na głównej liście **Agenci**, chyba że włączysz **Pokaż rozmowy o rekordach**.

## Usuwanie rekordu

**Usuń rekord** jest dostępne z uprawnieniem `records.delete` w menu **Akcje** rekordu lub w menu wiersza w Przeglądarce i wymaga potwierdzenia. Usunięty rekord znika z wyszukiwania, podglądów i okien wyboru relacji. Jego historia zostaje zachowana. Nie można usunąć rekordu w zablokowanym statusie, rekordu przesunięcia ani rekordu, który nadal ma saldo; zobacz [Stany magazynowe i inne salda](#stany-magazynowe-i-inne-salda). Usunięcie rekordu usuwa też jego [rekordy składowe](/pl/reference/blueprint/#rekordy-składowe), np. pozycje zamówienia. Jeśli któregoś z nich nie można usunąć, nic nie zostaje usunięte.

## Z wiersza poleceń

Wszystko, co opisuje ta strona, jest też dostępne przez [CLI](/pl/reference/cli/) i [API](/pl/reference/api/). Na przykład:

```sh
acli record create --blueprint product --values product.yaml
acli record update <record-id> --values changes.yaml --context-id <context-id>
acli record value-history <record-id>
acli record restore-value <record-id> <history-id>
acli file upload <record-id> main_photo --file photo.jpg
```
