// SPDX-License-Identifier: Apache-2.0
package main

import (
	"fmt"
	"os"
	"time"
)

func fib(n int64) int64 {
	if n <= 1 {
		return n
	}
	return fib(n-1) + fib(n-2)
}

func main() {
	t0 := time.Now()
	res := fib(42)
	dt := time.Since(t0).Nanoseconds()
	if res != 267914296 {
		os.Exit(1)
	}
	fmt.Println(dt)
}
