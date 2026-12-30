// The language comparison in C++. JSON: nlohmann/json, the most used library
#include "json.hpp"
#include <algorithm>
#include <chrono>
#include <cstdint>
#include <iostream>
#include <string>
#include <unordered_map>
#include <vector>

constexpr int LOOP = 5'000'000, NUMBERS = 200'000, RECORDS = 2'000, STRINGS = 100'000, KEYS = 500'000, ROUNDS = 6;

static std::vector<int32_t> make_numbers() {
    std::vector<int32_t> out;
    int64_t s = 42;
    for (int i = 0; i < NUMBERS; i++) out.push_back(int32_t(s = s * 48271 % 2147483647));
    return out;
}
static std::string make_text() {
    std::string out = "[";
    for (int i = 0; i < RECORDS; i++) {
        const auto n = std::to_string(i);
        out += (i ? "," : "") + ("{\"id\":" + n) + ",\"name\":\"item " + n + "\",\"tags\":[\"a\",\"b\"],\"value\":" + n + ".5}";
    }
    return out + "]";
}
static double loop(int n) {
    int64_t x = 0;
    for (int64_t i = 0; i < n; i++) x = (x + i * 7) % 1000003;
    return double(x);
}
static double sort(std::vector<int32_t> list) {
    std::sort(list.begin(), list.end());
    return list[100];
}
static double json(const std::string &text) {
    double sum = 0;
    for (const auto &r : nlohmann::json::parse(text)) sum += r["value"].get<double>() + double(r["tags"].size());
    return sum;
}
static double strings(int count) {
    size_t n = 0;
    for (int i = 0; i < count; i++) {
        const std::string key = "key-" + std::to_string(i);
        std::vector<std::string> parts;
        for (size_t from = 0, to; from != std::string::npos; from = to == std::string::npos ? to : to + 1) {
            to = key.find('-', from);
            parts.push_back(key.substr(from, to == std::string::npos ? to : to - from));
        }
        std::string joined;
        for (size_t p = 0; p < parts.size(); p++) joined += (p ? "_" : "") + parts[p];
        std::transform(joined.begin(), joined.end(), joined.begin(), [](unsigned char c) { return char(std::toupper(c)); });
        n += joined.size();
    }
    return double(n);
}
static double map(int count) {
    std::unordered_map<std::string, int64_t> m;
    for (int i = 0; i < count; i++) m["k" + std::to_string(i % 5000)] += i;
    int64_t sum = int64_t(m.size());
    for (const auto &[key, value] : m) sum += value;
    return double(sum);
}

int main() {
    const auto numbers = make_numbers();
    const auto text = make_text();
    // Read through volatile, so that a call with constant input is not computed once
    volatile int n_loop = LOOP, n_strings = STRINGS, n_keys = KEYS;
    nlohmann::json out;
    const auto measure = [&](const char *name, auto task) {
        double result = 0;
        for (int i = 0; i < ROUNDS; i++) {
            const auto start = std::chrono::steady_clock::now();
            result = task();
            out[name]["ms"].push_back(std::chrono::duration<double, std::milli>(std::chrono::steady_clock::now() - start).count());
        }
        out[name]["result"] = result;
    };
    measure("loop", [&] { return loop(n_loop); });
    measure("sort", [&] { return sort(numbers); });
    measure("json", [&] { return json(text); });
    measure("strings", [&] { return strings(n_strings); });
    measure("map", [&] { return map(n_keys); });
    std::cout << out << std::endl;
}
