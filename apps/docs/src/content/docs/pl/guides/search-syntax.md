---
title: Składnia wyszukiwania
description: Język zapytań Przeglądarki, od zwykłych terminów po kwalifikowane ścieżki relacji i symbole wieloznaczne.
---

Pole wyszukiwania Przeglądarki i pole `query` w `POST /records/search` korzystają z tego samego języka zapytań. Zapytania są sprawdzane względem schematu przed wykonaniem. Zapytanie, które odwołuje się do nieistniejącego atrybutu lub relacji, kończy się błędem, zamiast zwracać pusty wynik.

## Terminy

Zapytanie składa się z jednego lub kilku terminów oddzielonych spacjami. Rekord musi pasować do **każdego** terminu.

```text
linen shirt
```

dopasowuje rekordy, które zawierają zarówno „linen”, jak i „shirt”.

Nie ma operatorów `OR` i `NOT`, grupowania ani cudzysłowów, więc termin nie może zawierać spacji.

## Zwykłe terminy

Termin bez dwukropka przeszukuje własne atrybuty skalarne wybranego schematu. Pasuje w dowolnym miejscu wartości i nie rozróżnia wielkości liter. Liczby, daty i godziny pasują według zapisanej postaci, na przykład `2026-05`, więc `4` znajduje też 40 i 14. Aby znaleźć dokładną liczbę, podaj jej atrybut: zobacz [Liczby](#liczby). Nie podąża za relacjami, z wyjątkiem tych, które wskazuje etykieta schematu: gdy pozycja magazynowa ma etykietę z `product.name`, zwykły termin pasuje też do nazwy jej produktu, dla osób, które mogą odczytać ten produkt. Zobacz [`dropdown_option`](/pl/reference/blueprint/#dropdown_option).

Zwykły termin zagląda też do rekordów, które są [częścią](/pl/reference/blueprint/#rekordy-składowe) przeszukiwanych. Gdy pozycje zamówienia są częścią zamówień, `widget` znajduje zamówienia z pozycją wskazującą rekord, który ma „widget” w dowolnej ze swoich wartości, np. towar lub magazyn. Własne wartości pozycji nie są przeszukiwane, podobnie jak ich relacje z powrotem do zamówień. Każdy, kto może odczytać zamówienie, przeszukuje jego pozycje; rekordy, na które wskazują pozycje, są przeszukiwane tylko dla osób, które mogą odczytać każdy rekord ich schematów.

```text
linen
```

## Podobne słowa

Atrybut tekstowy z tagiem [`search:fuzzy`](/pl/reference/blueprint/#tagi-wyszukiwania) pasuje też do wartości podobnych do terminu o długości co najmniej czterech liter, więc termin znajduje inne formy tego samego słowa i drobne literówki: `tarcze` znajduje „Tarcza tnąca 125 mm”. Wartość zawierająca termin pasuje jak zwykle. Terminy zakończone `*` i terminy `*:` pasują dokładnie.

## Symbole wieloznaczne

Końcowy `*` dopasowuje dowolne zakończenie:

```text
sku:ABC-12*
```

`*` jest dozwolony tylko na końcu terminu i nie w terminie na atrybucie liczbowym ani logicznym.

## Terminy kwalifikowane

`selector:term` zawęża miejsce, w którym dopasowywany jest termin. Selektor to ścieżka z kropkami.

| Postać | Przykład | Dopasowuje |
| --- | --- | --- |
| `attribute:term` | `sku:ABC*` | Własny atrybut `sku` schematu. |
| `blueprint:term` | `product:linen` | Dowolny własny atrybut wybranego schematu. Schemat można wskazać kodem lub nazwą wyświetlaną, więc `Produkt:lniana` również działa. |
| `blueprint.attribute:term` | `product.sku:ABC*` | To samo co `sku:ABC*`, zapisane jawnie. |
| `relationship:term` | `colors:red` | Dowolny atrybut rekordu powiązanego przez `colors`. |
| `relationship.attribute:term` | `colors.name:red` | `name` rekordu powiązanego przez `colors`. |
| `rel.rel.attribute:term` | `category.parent.name:summer` | Przechodzi przez maksymalnie trzy relacje, a następnie dopasowuje jeden atrybut. |

Nazwy wyświetlane schematów są dopasowywane bez rozróżniania wielkości liter. Jeśli dwa schematy mają tę samą nazwę wyświetlaną, użyj kodu.

Pole wyszukiwania Przeglądarki podpowiada pola podczas pisania. Możesz wpisać kod pola lub jego etykietę, na przykład `kraj pochodzenia`; wybranie podpowiedzi wstawia kod. Etykiety służą tylko do znajdowania podpowiedzi: samo zapytanie musi zawierać kod.

Ostatni człon dłuższej ścieżki musi być atrybutem skalarnym, a nie relacją, plikiem ani atrybutem JSON. Termin może zawierać tylko jeden dwukropek.

Relacja może wskazywać rekordy kilku schematów, na przykład `item`, który jest produktem albo materiałem. Termin przez taką relację dopasowuje powiązane rekordy wszystkich tych schematów: `item:stal` przeszukuje wszystkie atrybuty powiązanego produktu lub materiału, a `item.name:stal` przeszukuje `name` w tych, które go mają. Atrybut, który ma tylko jeden z nich, na przykład `item.sku:HK*`, dopasowuje tylko rekordy tego schematu. Ścieżka może przejść przez taką relację dalej, do relacji, którą jej schematy deklarują tak samo: `item.brand.name:acme` podąża za `brand` w produktach, które ją mają. Jeśli schematy deklarują następną część różnie, na przykład jako relację do różnych schematów, termin jest odrzucany.

Gdy jednoczłonowy selektor może oznaczać zarówno nazwę schematu, jak i jeden z jego atrybutów lub jedną z relacji, pierwszeństwo ma schemat.

## Liczby

Termin kwalifikowany na atrybucie `number` lub `integer` porównuje wartość jako liczbę, zamiast dopasowywać jej tekst. `width_mm:4` znajduje 4 i 4,0, ale nie 40 ani 14.

| Postać | Przykład | Dopasowuje |
| --- | --- | --- |
| `attribute:n` | `width_mm:4` | Wartości równe 4. `width_mm:=4` oznacza to samo. |
| `attribute:>n` | `width_mm:>4` | Wartości większe niż 4. |
| `attribute:>=n` | `width_mm:>=4` | 4 i więcej. |
| `attribute:<n` | `width_mm:<4` | Wartości mniejsze niż 4. |
| `attribute:<=n` | `width_mm:<=4` | 4 i mniej. |
| `attribute:od..do` | `width_mm:40..60` | Od 40 do 60, łącznie z oboma końcami. |

Ułamki zapisuj z przecinkiem lub kropką: `width_mm:2,5` oznacza to samo co `width_mm:2.5`. Te postacie działają też na końcu ścieżki relacji, na przykład `spec.width_mm:40..60`. Przez relację do kilku schematów termin porównuje wartości w tych, które mają atrybut, a wszystkie muszą deklarować go z tym samym typem.

Atrybut `integer` przyjmuje tylko liczby całkowite, więc `qty:2,5` jest odrzucany. Odrzucana jest też wartość, która nie jest liczbą, na przykład `width_mm:abc`, symbol wieloznaczny, na przykład `width_mm:4*`, oraz zakres, który zaczyna się po swoim końcu, na przykład `width_mm:60..40`.

Atrybut `boolean` dopasowuje dokładnie `true` lub `false`, bez względu na wielkość liter: `in_stock:true`.

Zwykłe terminy i terminy `*:` nie wskazują atrybutu, więc nadal dopasowują liczby według ich tekstu. Daty, godziny i znaczniki czasu w każdym terminie pasują według tekstu, więc `due:2026-05` znajduje daty z maja 2026.

## Identyfikatory rekordów

`@id:` dopasowuje rekordy po ID zamiast po wartości. Kilka ID oddziel przecinkami, bez spacji. Rekord pasuje, gdy jego ID jest jednym z podanych:

```text
@id:0190a6f2-7c1e-7b3a-9c4d-2e5f6a7b8c9d,0190a6f2-7c1e-7b3a-9c4d-2e5f6a7b8c9e
```

Umieść `@id` na końcu ścieżki relacji, aby dopasować rekordy powiązane z jednym z podanych ID:

| Postać | Przykład | Dopasowuje |
| --- | --- | --- |
| `@id:ids` | `@id:…9c9d,…9c9e` | Rekordy wybranego schematu o jednym z tych ID. |
| `blueprint.@id:ids` | `product.@id:…9c9d` | To samo co `@id:…`, zapisane jawnie. |
| `relationship.@id:ids` | `colors.@id:…4a1b,…4a1c` | Rekordy powiązane przez `colors` z jednym z tych rekordów. |
| `rel.rel.@id:ids` | `category.parent.@id:…77e0` | Przechodzi przez maksymalnie trzy relacje, a następnie dopasowuje ID powiązanego rekordu. |

Termin może zawierać najwyżej 100 ID i nie obsługuje symboli wieloznacznych. ID, które nie istnieją lub należą do innego schematu, niczego nie dopasowują. Pozostałe terminy nadal obowiązują, więc `@id:… linen` zostawia tylko te z podanych rekordów, które zawierają też „linen”.

Lista jest częścią zapytania, więc zapisanie wyszukiwania jako [zapisanego wyszukiwania](/pl/guides/explore/#zapisywanie-i-udostępnianie-wyszukiwań) zachowuje stały wybór rekordów.

## Rekordy, które wskazują na wybrane

Ścieżka może też zaczynać się od innego schematu, którego rekordy wskazują na wybrany schemat, nawet jeśli wybrany schemat nie ma relacji w drugą stronę. Załóżmy, że pozycje zamówienia mają relację `order` do zamówień i relację `item` do towarów. Przy wyszukiwaniu zamówień:

| Postać | Przykład | Dopasowuje |
| --- | --- | --- |
| `blueprint:term` | `order_line:pilne` | Zamówienia z pozycją, która ma „pilne” w dowolnej własnej wartości. |
| `blueprint.attribute:term` | `order_line.quantity:>=5` | Zamówienia z pozycją, której `quantity` wynosi co najmniej 5. |
| `blueprint.relationship:term` | `order_line.item:widget` | Zamówienia z pozycją powiązaną z towarem, który ma „widget” w dowolnej wartości. |
| `blueprint.rel.attribute:term` | `order_line.item.name:widget` | Zamówienia z pozycją, której towar ma „widget” w `name`. |
| `blueprint.rel.@id:ids` | `order_line.item.@id:…4a1b` | Zamówienia z pozycją powiązaną z tym towarem. |

Gdy pozycje są [rekordami składowymi](/pl/reference/blueprint/#rekordy-składowe) zamówień przez atrybut `owned_records`, np. `lines`, ścieżka może zamiast tego zaczynać się od kodu tego atrybutu:

| Postać | Przykład | Dopasowuje |
| --- | --- | --- |
| `attribute:term` | `lines:pilne` | Zamówienia z pozycją, która ma „pilne” w dowolnej własnej wartości. |
| `attribute.attribute:term` | `lines.quantity:>=5` | Zamówienia z pozycją, której `quantity` wynosi co najmniej 5. |
| `attribute.relationship:term` | `lines.item:widget` | Zamówienia z pozycją powiązaną z towarem, który ma „widget” w dowolnej wartości. |
| `attribute.rel.attribute:term` | `lines.item.name:widget` | Zamówienia z pozycją, której towar ma „widget” w `name`. |
| `attribute.rel.@id:ids` | `lines.item.@id:…4a1b` | Zamówienia z pozycją powiązaną z tym towarem. |

Zamówienie pasuje, gdy pasuje co najmniej jedna z jego pozycji. Usunięte pozycje i usunięte powiązania się nie liczą. Pierwszy człon wskazuje schemat pozycji kodem lub nazwą wyświetlaną albo atrybut `owned_records` kodem, bez rozróżniania wielkości liter. Krok do pozycji liczy się jako jedna z trzech relacji, przez które może przejść ścieżka, więc `order_line.item.category.name:narzędzia` i `lines.item.category.name:narzędzia` to najdłuższe takie ścieżki.

- Pierwszeństwo mają własne relacje wybranego schematu i jego własna nazwa: pierwszy człon, który wskazuje jedną z nich, nigdy nie jest odczytywany jako inny schemat.
- Schemat pozycji musi wskazywać wybrany schemat dokładnie jedną relacją albo kilkoma, z których jedna jest relacją zwrotną atrybutu [`owned_records`](/pl/reference/blueprint/#rekordy-składowe) wybranego schematu; termin podąża wtedy za nią. W przeciwnym razie, na przykład przy `from_order` i `to_order` przesunięcia, termin jest odrzucany jako niejednoznaczny.
- Rekordy wskazujące są przeszukiwane tylko dla osoby, która może czytać wszystkie rekordy ich schematu. Dla pozostałych termin przez nie niczego nie dopasowuje. Wyjątkiem są rekordy składowe wybranych: każdy, kto może odczytać zamówienie, przeszukuje jego pozycje. Relacje dalej niż pozycje podlegają zwykłej zasadzie.

Każdy termin jest sprawdzany osobno, więc `order_line.item.name:widget order_line.quantity:>=5` może dopasować zamówienie, w którym widget jest na jednej pozycji, a duża ilość na innej.

## Wyszukiwanie globalne

`*:term` przeszukuje wszystkie schematy, a następnie cofa się wzdłuż relacji, maksymalnie o trzy kroki, aby znaleźć rekordy wybranego schematu powiązane z dopasowaniem.

```text
*:red
```

znajduje produkty, które same są czerwone, produkty powiązane z kolorem o nazwie red oraz produkty powiązane z rodziną powiązaną z czymś czerwonym.

Wyszukiwanie globalne to najbardziej kosztowna postać zapytania. Ma limity po stronie serwera dotyczące liczby sprawdzanych wartości, rekordów i powiązań oraz limit czasu 250 ms na każdy odczyt z bazy danych. Jeśli zapytanie je przekroczy, żądanie kończy się błędem `422`, zamiast zwracać częściowe wyniki. W takim przypadku zawęź zapytanie kwalifikowanym selektorem.

## Łączenie z filtrami i fasetami

Zapytanie, [filtry atrybutów](/pl/guides/explore/#filtry), [fasety relacji](/pl/guides/explore/#fasety-relacji), zakres wersji i filtry tagów systemowych zawężają ten sam zbiór wyników. Liczniki faset uwzględniają tylko zapytanie i zakres wersji. Filtry atrybutów i inne fasety na nie nie wpływają, więc licznik może być wyższy niż przefiltrowana lista wyników.
