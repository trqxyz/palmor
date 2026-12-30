// The language comparison in Go
package main

import (
	"encoding/json"
	"fmt"
	"os"
	"slices"
	"strconv"
	"strings"
	"time"
)

const (
	loopCount   = 5_000_000
	numberCount = 200_000
	recordCount = 2_000
	stringCount = 100_000
	keyCount    = 500_000
	rounds      = 6
)

type record struct {
	ID    int      `json:"id"`
	Name  string   `json:"name"`
	Tags  []string `json:"tags"`
	Value float64  `json:"value"`
}

type timing struct {
	Ms     []float64 `json:"ms"`
	Result float64   `json:"result"`
}

func loop() float64 {
	x := 0
	for i := range loopCount {
		x = (x + i*7) % 1000003
	}
	return float64(x)
}

func sortNumbers(numbers []int32) float64 {
	list := slices.Clone(numbers)
	slices.Sort(list)
	return float64(list[100])
}

func parse(text []byte) float64 {
	var records []record
	if err := json.Unmarshal(text, &records); err != nil {
		panic(err)
	}
	sum := 0.0
	for _, r := range records {
		sum += r.Value + float64(len(r.Tags))
	}
	return sum
}

func stringWork() float64 {
	n := 0
	for i := range stringCount {
		n += len(strings.ToUpper(strings.Join(strings.Split("key-"+strconv.Itoa(i), "-"), "_")))
	}
	return float64(n)
}

func hashMap() float64 {
	m := map[string]int{}
	for i := range keyCount {
		m["k"+strconv.Itoa(i%5000)] += i
	}
	sum := len(m)
	for _, v := range m {
		sum += v
	}
	return float64(sum)
}

func main() {
	numbers := make([]int32, numberCount)
	s := int64(42)
	for i := range numbers {
		s = s * 48271 % 2147483647
		numbers[i] = int32(s)
	}
	records := make([]record, recordCount)
	for i := range records {
		records[i] = record{i, fmt.Sprintf("item %d", i), []string{"a", "b"}, float64(i) + 0.5}
	}
	text, _ := json.Marshal(records)

	out := map[string]*timing{}
	measure := func(name string, task func() float64) {
		t := &timing{}
		for range rounds {
			start := time.Now()
			t.Result = task()
			t.Ms = append(t.Ms, float64(time.Since(start).Nanoseconds())/1e6)
		}
		out[name] = t
	}
	measure("loop", loop)
	measure("sort", func() float64 { return sortNumbers(numbers) })
	measure("json", func() float64 { return parse(text) })
	measure("strings", stringWork)
	measure("map", hashMap)
	json.NewEncoder(os.Stdout).Encode(out)
}
